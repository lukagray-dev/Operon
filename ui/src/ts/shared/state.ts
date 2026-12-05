/**
 * Shared reactive UI state store for cross-component coordination.
 *
 * Holds pure in-memory UI state (sidebar visibility, right sidebar, git diff,
 * terminal drawer, active mode, maximize state, and open titlebar menu) with
 * zero DOM dependencies so it remains 100% unit-testable in Node.
 */

import type { SessionMode } from "./types.js";

/** Identifiers matching the five top-level titlebar menus (`data-menu="..."`). */
export type TitlebarMenuId = "file" | "view" | "mode" | "window" | "help";

/** Immutable snapshot of the shared UI state exposed to subscribers. */
export interface AppStateSnapshot {
  sidebarOpen: boolean;
  rightSidebarOpen: boolean;
  gitDiffOpen: boolean;
  terminalOpen: boolean;
  settingsOpen: boolean;
  activeMode: SessionMode;
  isMaximized: boolean;
  activeMenu: TitlebarMenuId | null;
  activeSessionId: string | null;
  activeWorkspaceDir: string | null;
}

type StateChangeListener = (snapshot: AppStateSnapshot) => void;

const DEFAULT_SNAPSHOT: AppStateSnapshot = {
  sidebarOpen: true,
  rightSidebarOpen: false,
  gitDiffOpen: false,
  terminalOpen: false,
  settingsOpen: false,
  activeMode: "work",
  isMaximized: false,
  activeMenu: null,
  activeSessionId: null,
  activeWorkspaceDir: null,
};

/**
 * Central state coordinator shared by the titlebar and upcoming feature panels
 * (`left-sidebar`, `right-sidebar`, `main-content`, and `settings`).
 */
export class AppStateManager {
  private state: AppStateSnapshot = { ...DEFAULT_SNAPSHOT };
  private readonly listeners = new Set<StateChangeListener>();

  /** Returns a shallow copy of the full state snapshot. */
  public getSnapshot(): AppStateSnapshot {
    return { ...this.state };
  }

  public getSidebarOpen(): boolean {
    return this.state.sidebarOpen;
  }

  public setSidebarOpen(open: boolean): void {
    this.update({ sidebarOpen: open });
  }

  public toggleSidebar(): boolean {
    const next = !this.state.sidebarOpen;
    this.update({ sidebarOpen: next });
    return next;
  }

  public getRightSidebarOpen(): boolean {
    return this.state.rightSidebarOpen;
  }

  public setRightSidebarOpen(open: boolean): void {
    this.update({ rightSidebarOpen: open });
  }

  public toggleRightSidebar(): boolean {
    const next = !this.state.rightSidebarOpen;
    this.update({ rightSidebarOpen: next });
    return next;
  }

  public getGitDiffOpen(): boolean {
    return this.state.gitDiffOpen;
  }

  public setGitDiffOpen(open: boolean): void {
    this.update({ gitDiffOpen: open });
  }

  public toggleGitDiff(): boolean {
    const next = !this.state.gitDiffOpen;
    this.update({ gitDiffOpen: next });
    return next;
  }

  public getTerminalOpen(): boolean {
    return this.state.terminalOpen;
  }

  public setTerminalOpen(open: boolean): void {
    this.update({ terminalOpen: open });
  }

  public toggleTerminal(): boolean {
    const next = !this.state.terminalOpen;
    this.update({ terminalOpen: next });
    return next;
  }

  public getSettingsOpen(): boolean {
    return this.state.settingsOpen;
  }

  public setSettingsOpen(open: boolean): void {
    this.update({ settingsOpen: open });
  }

  public toggleSettings(): boolean {
    const next = !this.state.settingsOpen;
    this.update({ settingsOpen: next });
    return next;
  }

  public getActiveMode(): SessionMode {
    return this.state.activeMode;
  }

  public setActiveMode(mode: SessionMode): void {
    this.update({ activeMode: mode });
  }

  public getIsMaximized(): boolean {
    return this.state.isMaximized;
  }

  public setIsMaximized(maximized: boolean): void {
    this.update({ isMaximized: maximized });
  }

  public getActiveMenu(): TitlebarMenuId | null {
    return this.state.activeMenu;
  }

  public setActiveMenu(menu: TitlebarMenuId | null): void {
    this.update({ activeMenu: menu });
  }

  public getActiveSessionId(): string | null {
    return this.state.activeSessionId;
  }

  public setActiveSessionId(sessionId: string | null): void {
    this.update({ activeSessionId: sessionId });
  }

  public getActiveWorkspaceDir(): string | null {
    return this.state.activeWorkspaceDir;
  }

  public setActiveWorkspaceDir(workspaceDir: string | null): void {
    this.update({ activeWorkspaceDir: workspaceDir });
  }

  /** Registers a listener invoked synchronously whenever any tracked field changes. */
  public subscribe(listener: StateChangeListener): () => void {
    this.listeners.add(listener);
    return () => {
      this.listeners.delete(listener);
    };
  }

  /** Resets all fields back to initial defaults (intended for deterministic unit tests). */
  public resetForTests(): void {
    this.state = { ...DEFAULT_SNAPSHOT };
    this.notify();
  }

  private update(patch: Partial<AppStateSnapshot>): void {
    let changed = false;
    for (const key of Object.keys(patch) as Array<keyof AppStateSnapshot>) {
      if (this.state[key] !== patch[key]) {
        changed = true;
        break;
      }
    }
    if (!changed) {
      return;
    }

    this.state = { ...this.state, ...patch };
    this.notify();
  }

  private notify(): void {
    const snapshot = this.getSnapshot();
    for (const listener of this.listeners) {
      listener(snapshot);
    }
  }
}

/** Singleton shared UI state instance imported across feature modules. */
export const appState = new AppStateManager();
