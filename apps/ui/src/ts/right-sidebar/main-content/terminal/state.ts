/**
 * Pure State Manager for the Right Sidebar Terminal Panel
 * (`apps/ui/src/ts/right-sidebar/main-content/terminal/state.ts`).
 *
 * Manages multiple interactive terminal instances, active shell selection,
 * right-sidebar drawer visibility (`Terminals` list), and structured prompt/output
 * buffers. Kept 100% DOM-free so shell lifecycle behavior can be unit-tested in Node.
 */

import type { TerminalBufferEntry, TerminalDisplayModel, TerminalInstance } from "./types.js";

type TerminalListener = () => void;

/** Infers whether the active workspace/host expects PowerShell or POSIX bash. */
export function resolveDefaultShellSpec(workspaceDir: string | null): {
  title: string;
  shellName: string;
  bannerText: string;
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
    const cwd = trimmedDir || "D:\\Operon";
    return {
      title: "powershell.exe",
      shellName: "powershell.exe",
      bannerText:
        "Windows PowerShell 5.1\r\nCopyright (C) Microsoft Corporation. All rights reserved.",
      cwd,
      promptPrefix: `PS ${cwd}> `,
    };
  }

  const cwd = trimmedDir || "~/workspace";
  return {
    title: "bash",
    shellName: "bash",
    bannerText: "Operon Interactive Shell (bash)",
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
      bannerText: spec.bannerText,
      promptPrefix: spec.promptPrefix,
      entries: [
        {
          id: `term_entry_${this.entrySeq++}`,
          kind: "banner",
          text: spec.bannerText,
          cwdSnapshot: spec.cwd,
          timestampMs: Date.now(),
        },
      ],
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

  /** Appends an external output line (e.g., from a streamed PTY chunk or command). */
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
   * Records a submitted shell line in the terminal buffer.
   * Local UI-safe commands (`clear`, `cls`, `pwd`) execute deterministically right away;
   * all other commands wait for the PTY backend wiring phase without fabricating output.
   */
  public submitCommand(terminalId: string, rawCommand: string): void {
    const target = this.terminals.find((term) => term.id === terminalId);
    if (!target) {
      return;
    }

    const command = rawCommand.trim();
    if (!command) {
      // Pressing Enter on an empty line simply advances a fresh prompt line.
      target.entries.push({
        id: `term_entry_${this.entrySeq++}`,
        kind: "command",
        text: "",
        cwdSnapshot: target.cwd,
        timestampMs: Date.now(),
      });
      this.notify();
      return;
    }

    const lower = command.toLowerCase();
    if (lower === "clear" || lower === "cls") {
      target.entries = [];
      this.notify();
      return;
    }

    target.entries.push({
      id: `term_entry_${this.entrySeq++}`,
      kind: "command",
      text: command,
      cwdSnapshot: target.cwd,
      timestampMs: Date.now(),
    });

    if (lower === "pwd") {
      target.entries.push({
        id: `term_entry_${this.entrySeq++}`,
        kind: "output",
        text: target.cwd,
        cwdSnapshot: target.cwd,
        timestampMs: Date.now(),
      });
    } else if (/^echo\s+/i.test(command)) {
      target.entries.push({
        id: `term_entry_${this.entrySeq++}`,
        kind: "output",
        text: command.replace(/^echo\s+/i, "").replace(/^["']|["']$/g, ""),
        cwdSnapshot: target.cwd,
        timestampMs: Date.now(),
      });
    } else {
      target.entries.push({
        id: `term_entry_${this.entrySeq++}`,
        kind: "output",
        text: `PTY execution for "${command}" awaits backend terminal transport wiring.`,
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
