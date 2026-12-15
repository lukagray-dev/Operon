/**
 * Pure State Manager for the Right Sidebar Terminal Panel
 * (`apps/ui/src/ts/right-sidebar/main-content/terminal/state.ts`).
 *
 * Manages terminal instances, active selection, right-sidebar drawer visibility,
 * and command/output scrollback buffers without executing or fabricating fake shell output.
 */

import type { TerminalBufferEntry, TerminalDisplayModel, TerminalInstance } from "./types.js";

type TerminalListener = () => void;

/** Resolves the shell executable label and prompt format for a workspace path. */
export function resolveDefaultShellSpec(workspaceDir: string | null): {
  title: string;
  shellName: string;
  cwd: string;
  promptPrefix: string;
} {
  const trimmedDir = workspaceDir?.trim() || "";
  const explicitPosix = trimmedDir.startsWith("/") || trimmedDir.startsWith("~");
  const looksWindows =
    !explicitPosix &&
    (/^[a-zA-Z]:[\\/]/.test(trimmedDir) ||
      trimmedDir.startsWith("\\\\") ||
      (!trimmedDir && typeof navigator !== "undefined" && /win/i.test(navigator.platform || "")));

  if (looksWindows) {
    const cwd = trimmedDir || ".";
    return {
      title: "powershell.exe",
      shellName: "powershell.exe",
      cwd,
      promptPrefix: `PS ${cwd}> `,
    };
  }

  const cwd = trimmedDir || ".";
  return {
    title: "bash",
    shellName: "bash",
    cwd,
    promptPrefix: `${cwd} $ `,
  };
}

class TerminalStateManager {
  private terminals: TerminalInstance[] = [];
  private activeTerminalId: string | null = null;
  private sidebarOpen = true;
  private terminalSeq = 1;
  private entrySeq = 1;
  private readonly listeners = new Set<TerminalListener>();

  /** Ensures at least one terminal instance exists whenever the Terminal tab opens. */
  public ensureDefaultTerminal(workspaceDir: string | null): TerminalInstance {
    if (this.terminals.length > 0) {
      const active = this.getActiveTerminal();
      if (active) {
        return active;
      }
      this.activeTerminalId = this.terminals[0].id;
      this.notify();
      return this.cloneInstance(this.terminals[0]);
    }
    return this.createTerminal(workspaceDir);
  }

  /** Creates a new terminal instance, selects it immediately, and notifies subscribers. */
  public createTerminal(workspaceDir: string | null, customTitle?: string): TerminalInstance {
    const spec = resolveDefaultShellSpec(workspaceDir);
    const sameBaseCount = this.terminals.filter(
      (term) => term.shellName.toLowerCase() === spec.shellName.toLowerCase(),
    ).length;

    const title = customTitle?.trim()
      ? customTitle.trim()
      : sameBaseCount === 0
        ? spec.title
        : `${spec.title} (${sameBaseCount + 1})`;

    const created: TerminalInstance = {
      id: `term_${this.terminalSeq++}`,
      title,
      shellName: spec.shellName,
      cwd: spec.cwd,
      status: "idle",
      bannerText: "",
      promptPrefix: spec.promptPrefix,
      entries: [],
      createdAtMs: Date.now(),
    };

    this.terminals.push(created);
    this.activeTerminalId = created.id;
    this.notify();
    return this.cloneInstance(created);
  }

  public getTerminals(): TerminalInstance[] {
    return this.terminals.map((term) => this.cloneInstance(term));
  }

  public getActiveTerminalId(): string | null {
    return this.activeTerminalId;
  }

  public getActiveTerminal(): TerminalInstance | null {
    if (!this.activeTerminalId) {
      return null;
    }
    const found = this.terminals.find((term) => term.id === this.activeTerminalId);
    return found ? this.cloneInstance(found) : null;
  }

  public isSidebarOpen(): boolean {
    return this.sidebarOpen;
  }

  public setSidebarOpen(open: boolean): void {
    if (this.sidebarOpen === open) {
      return;
    }
    this.sidebarOpen = open;
    this.notify();
  }

  public toggleSidebar(): boolean {
    this.sidebarOpen = !this.sidebarOpen;
    this.notify();
    return this.sidebarOpen;
  }

  public selectTerminal(terminalId: string): void {
    if (this.activeTerminalId === terminalId) {
      return;
    }
    if (!this.terminals.some((term) => term.id === terminalId)) {
      return;
    }
    this.activeTerminalId = terminalId;
    this.notify();
  }

  /** Kills and removes a terminal instance, falling back cleanly if another exists. */
  public closeTerminal(terminalId: string): void {
    const idx = this.terminals.findIndex((term) => term.id === terminalId);
    if (idx === -1) {
      return;
    }
    this.terminals.splice(idx, 1);
    if (this.activeTerminalId === terminalId) {
      const next = this.terminals[idx] ?? this.terminals[idx - 1] ?? null;
      this.activeTerminalId = next ? next.id : null;
    }
    this.notify();
  }

  /** Clears scrollback entries for a terminal while preserving its active prompt. */
  public clearTerminal(terminalId: string): void {
    const target = this.terminals.find((term) => term.id === terminalId);
    if (!target) {
      return;
    }
    target.entries = [];
    this.notify();
  }

  /** Applies initial shell metadata/banner received from `terminal.spawn` RPC. */
  public applySpawnMetadata(
    terminalId: string,
    opts: { banner?: string; cwd?: string; promptPrefix?: string },
  ): void {
    const target = this.terminals.find((term) => term.id === terminalId);
    if (!target) {
      return;
    }
    if (opts.cwd) {
      target.cwd = opts.cwd;
    }
    if (opts.promptPrefix) {
      target.promptPrefix = opts.promptPrefix;
    }
    if (opts.banner && !target.bannerText) {
      target.bannerText = opts.banner;
      target.entries.unshift({
        id: `term_entry_${this.entrySeq++}`,
        kind: "banner",
        text: opts.banner,
        cwdSnapshot: target.cwd,
        timestampMs: Date.now(),
      });
    }
    this.notify();
  }

  /** Appends a real or mock-transport PTY output/error chunk to `terminalId`. */
  public appendEntry(terminalId: string, kind: TerminalBufferEntry["kind"], text: string): void {
    const target = this.terminals.find((term) => term.id === terminalId);
    if (!target) {
      return;
    }
    target.entries.push({
      id: `term_entry_${this.entrySeq++}`,
      kind,
      text,
      cwdSnapshot: target.cwd,
      timestampMs: Date.now(),
    });
    this.notify();
  }

  /**
   * Records a submitted shell line locally (handling UI buffer `clear`/`cls` directly)
   * and returns the trimmed command when remote execution via `ipc.ts` is required.
   */
  public recordSubmittedCommand(
    terminalId: string,
    rawCommand: string,
  ): { command: string; cwd: string } | null {
    const target = this.terminals.find((term) => term.id === terminalId);
    if (!target) {
      return null;
    }

    const command = rawCommand.trim();
    if (!command) {
      target.entries.push({
        id: `term_entry_${this.entrySeq++}`,
        kind: "command",
        text: "",
        cwdSnapshot: target.cwd,
        timestampMs: Date.now(),
      });
      this.notify();
      return null;
    }

    const lower = command.toLowerCase();
    if (lower === "clear" || lower === "cls") {
      target.entries = [];
      this.notify();
      return null;
    }

    target.status = "running";
    target.entries.push({
      id: `term_entry_${this.entrySeq++}`,
      kind: "command",
      text: command,
      cwdSnapshot: target.cwd,
      timestampMs: Date.now(),
    });
    this.notify();
    return { command, cwd: target.cwd };
  }

  /** Marks a terminal command finished after `terminal.exec` completes or fails. */
  public finishCommand(
    terminalId: string,
    opts: { output?: string; error?: string; cwd?: string },
  ): void {
    const target = this.terminals.find((term) => term.id === terminalId);
    if (!target) {
      return;
    }
    target.status = "idle";
    if (opts.cwd) {
      target.cwd = opts.cwd;
      target.promptPrefix =
        target.shellName === "powershell.exe" ? `PS ${opts.cwd}> ` : `${opts.cwd} $ `;
    }
    if (opts.output) {
      target.entries.push({
        id: `term_entry_${this.entrySeq++}`,
        kind: "output",
        text: opts.output,
        cwdSnapshot: target.cwd,
        timestampMs: Date.now(),
      });
    }
    if (opts.error) {
      target.entries.push({
        id: `term_entry_${this.entrySeq++}`,
        kind: "error",
        text: opts.error,
        cwdSnapshot: target.cwd,
        timestampMs: Date.now(),
      });
    }
    this.notify();
  }

  public reset(): void {
    this.terminals = [];
    this.activeTerminalId = null;
    this.sidebarOpen = true;
    this.notify();
  }

  public getDisplayModel(): TerminalDisplayModel {
    return {
      terminals: this.getTerminals(),
      activeTerminalId: this.activeTerminalId,
      activeTerminal: this.getActiveTerminal(),
      sidebarOpen: this.sidebarOpen,
    };
  }

  public subscribe(listener: TerminalListener): () => void {
    this.listeners.add(listener);
    return () => {
      this.listeners.delete(listener);
    };
  }

  private cloneInstance(instance: TerminalInstance): TerminalInstance {
    return {
      ...instance,
      entries: instance.entries.map((entry) => ({ ...entry })),
    };
  }

  private notify(): void {
    for (const listener of this.listeners) {
      listener();
    }
  }
}

export const terminalState = new TerminalStateManager();
