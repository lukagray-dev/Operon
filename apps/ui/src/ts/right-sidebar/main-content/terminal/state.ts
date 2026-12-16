/** Terminal tab metadata. xterm owns input, screen state and scrollback. */
import type { TerminalDisplayModel, TerminalInstance } from "./types.js";

type Listener = () => void;

class TerminalStateManager {
  private terminals: TerminalInstance[] = [];
  private activeTerminalId: string | null = null;
  private sidebarOpen = true;
  private initialized = false;
  private readonly listeners = new Set<Listener>();

  public ensureDefaultTerminal(workspaceDir: string | null): void {
    if (!this.initialized) this.createTerminal(workspaceDir);
  }

  public createTerminal(workspaceDir: string | null): TerminalInstance {
    this.initialized = true;
    const instance: TerminalInstance = {
      id: `term_${crypto.randomUUID()}`,
      title: "Terminal",
      cwd: workspaceDir,
      status: "starting",
    };
    this.terminals.push(instance);
    this.activeTerminalId = instance.id;
    this.notify();
    return { ...instance };
  }

  public getTerminals(): TerminalInstance[] {
    return this.terminals.map((instance) => ({ ...instance }));
  }

  public getActiveTerminalId(): string | null {
    return this.activeTerminalId;
  }

  public getActiveTerminal(): TerminalInstance | null {
    const current = this.terminals.find((instance) => instance.id === this.activeTerminalId);
    return current ? { ...current } : null;
  }

  public isSidebarOpen(): boolean {
    return this.sidebarOpen;
  }

  public toggleSidebar(): boolean {
    this.sidebarOpen = !this.sidebarOpen;
    this.notify();
    return this.sidebarOpen;
  }

  public selectTerminal(id: string): void {
    if (this.activeTerminalId === id || !this.terminals.some((term) => term.id === id)) return;
    this.activeTerminalId = id;
    this.notify();
  }

  public closeTerminal(id: string): void {
    const index = this.terminals.findIndex((term) => term.id === id);
    if (index === -1) return;
    this.terminals.splice(index, 1);
    if (this.activeTerminalId === id) {
      this.activeTerminalId = (this.terminals[index] ?? this.terminals[index - 1])?.id ?? null;
    }
    this.notify();
  }

  public started(id: string, shell: string, cwd: string): void {
    const entry = this.terminals.find((term) => term.id === id);
    // A process can exit before its spawn response reaches the UI.
    if (entry?.status !== "starting") return;
    entry.cwd = cwd;
    const titles = new Set(
      this.terminals.filter((term) => term.id !== id).map((term) => term.title),
    );
    let title = shell;
    for (let index = 2; titles.has(title); index++) title = `${shell} (${index})`;
    entry.title = title;
    entry.status = "running";
    this.notify();
  }

  public exited(id: string): void {
    const entry = this.terminals.find((term) => term.id === id);
    if (!entry || entry.status === "exited") return;
    entry.status = "exited";
    this.notify();
  }

  public reset(): void {
    if (!this.initialized && this.sidebarOpen) return;
    this.terminals = [];
    this.activeTerminalId = null;
    this.sidebarOpen = true;
    this.initialized = false;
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

  public subscribe(listener: Listener): () => void {
    this.listeners.add(listener);
    return () => this.listeners.delete(listener);
  }

  private notify(): void {
    for (const listener of this.listeners) listener();
  }
}

export const terminalState = new TerminalStateManager();
