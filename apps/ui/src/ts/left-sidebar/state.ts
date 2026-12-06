/**
 * Left Sidebar local state & pure session grouping logic (`apps/ui/src/ts/left-sidebar/state.ts`).
 *
 * Keeps raw session lists, section collapse states, and deterministic grouping
 * pure and DOM-free so all filtering/sorting rules are thoroughly unit-tested.
 */

import type { SessionMode, SessionSummary } from "../shared/types.js";
import type { SidebarProjectGroup, SidebarRenderModel } from "./types.js";

type SidebarChangeListener = () => void;

/** Extracts the leaf folder name from either Windows (`D:\Operon`) or POSIX (`/home/app`) paths. */
export function extractWorkspaceFolderName(workspaceDir: string): string {
  const trimmed = workspaceDir.replace(/[\\/]+$/, "");
  if (!trimmed) {
    return workspaceDir;
  }
  const parts = trimmed.split(/[\\/]/);
  return parts[parts.length - 1] || trimmed;
}

/** Sorts sessions with pinned items first, followed by most recently updated. */
function sortSessionsForSidebar(items: SessionSummary[]): SessionSummary[] {
  return [...items].sort((a, b) => {
    if (a.pinned !== b.pinned) {
      return a.pinned ? -1 : 1;
    }
    return b.updated_at.localeCompare(a.updated_at);
  });
}

/**
 * Groups and filters `sessions` into Projects, Standalone Chats, and Channel lists
 * according to the active `mode` (`work` vs `research`) and `searchQuery`.
 */
export function buildSidebarRenderModel(
  sessions: SessionSummary[],
  mode: SessionMode,
  searchQuery: string,
): SidebarRenderModel {
  const query = searchQuery.trim().toLowerCase();

  const matching = sessions.filter((item) => {
    if (item.archived || item.mode !== mode) {
      return false;
    }
    if (!query) {
      return true;
    }
    const inTitle = item.title.toLowerCase().includes(query);
    const inWorkspace = (item.workspace_dir ?? "").toLowerCase().includes(query);
    const inChannel = (item.channel ?? "").toLowerCase().includes(query);
    return inTitle || inWorkspace || inChannel;
  });

  if (mode === "research") {
    return {
      mode,
      projects: [],
      chats: sortSessionsForSidebar(matching),
      whatsapp: [],
      telegram: [],
    };
  }

  const projectMap = new Map<string, SessionSummary[]>();
  const chats: SessionSummary[] = [];
  const whatsapp: SessionSummary[] = [];
  const telegram: SessionSummary[] = [];

  for (const item of matching) {
    if (item.channel === "whatsapp") {
      whatsapp.push(item);
      continue;
    }
    if (item.channel === "telegram") {
      telegram.push(item);
      continue;
    }
    if (item.channel !== null) {
      // Other future connectors also surface under standalone unless grouped later.
      chats.push(item);
      continue;
    }
    if (item.workspace_dir) {
      const bucket = projectMap.get(item.workspace_dir) ?? [];
      bucket.push(item);
      projectMap.set(item.workspace_dir, bucket);
      continue;
    }
    chats.push(item);
  }

  const projects: SidebarProjectGroup[] = [];
  for (const [workspace, groupSessions] of projectMap.entries()) {
    projects.push({
      workspace,
      name: extractWorkspaceFolderName(workspace),
      sessions: sortSessionsForSidebar(groupSessions),
    });
  }
  projects.sort((a, b) => a.name.localeCompare(b.name));

  return {
    mode,
    projects,
    chats: sortSessionsForSidebar(chats),
    whatsapp: sortSessionsForSidebar(whatsapp),
    telegram: sortSessionsForSidebar(telegram),
  };
}

/** Manages Left Sidebar session cache, search filter, and collapsible sections. */
export class SidebarStateManager {
  private sessions: SessionSummary[] = [];
  private searchQuery = "";
  private projectsCollapsed = false;
  private chatsCollapsed = false;
  private whatsappCollapsed = false;
  private telegramCollapsed = false;
  private readonly collapsedProjects = new Set<string>();
  private readonly listeners = new Set<SidebarChangeListener>();

  public getSessions(): SessionSummary[] {
    return this.sessions;
  }

  public setSessions(sessions: SessionSummary[]): void {
    this.sessions = [...sessions];
    this.notify();
  }

  public getSearchQuery(): string {
    return this.searchQuery;
  }

  public setSearchQuery(query: string): void {
    if (this.searchQuery !== query) {
      this.searchQuery = query;
      this.notify();
    }
  }

  public isProjectsCollapsed(): boolean {
    return this.projectsCollapsed;
  }

  public toggleProjectsCollapsed(): void {
    this.projectsCollapsed = !this.projectsCollapsed;
    this.notify();
  }

  public isChatsCollapsed(): boolean {
    return this.chatsCollapsed;
  }

  public toggleChatsCollapsed(): void {
    this.chatsCollapsed = !this.chatsCollapsed;
    this.notify();
  }

  public isWhatsAppCollapsed(): boolean {
    return this.whatsappCollapsed;
  }

  public toggleWhatsAppCollapsed(): void {
    this.whatsappCollapsed = !this.whatsappCollapsed;
    this.notify();
  }

  public isTelegramCollapsed(): boolean {
    return this.telegramCollapsed;
  }

  public toggleTelegramCollapsed(): void {
    this.telegramCollapsed = !this.telegramCollapsed;
    this.notify();
  }

  public isProjectCollapsed(workspace: string): boolean {
    return this.collapsedProjects.has(workspace);
  }

  public toggleProjectCollapsed(workspace: string): void {
    if (this.collapsedProjects.has(workspace)) {
      this.collapsedProjects.delete(workspace);
    } else {
      this.collapsedProjects.add(workspace);
    }
    this.notify();
  }

  public subscribe(listener: SidebarChangeListener): () => void {
    this.listeners.add(listener);
    return () => {
      this.listeners.delete(listener);
    };
  }

  /** Clears state cleanly for deterministic unit tests. */
  public resetForTests(): void {
    this.sessions = [];
    this.searchQuery = "";
    this.projectsCollapsed = false;
    this.chatsCollapsed = false;
    this.whatsappCollapsed = false;
    this.telegramCollapsed = false;
    this.collapsedProjects.clear();
    this.notify();
  }

  private notify(): void {
    for (const listener of this.listeners) {
      listener();
    }
  }
}

export const sidebarState = new SidebarStateManager();
