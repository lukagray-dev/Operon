/**
 * Pure state manager, Tabbar controller, and view-model helpers for the Right Sidebar
 * (`apps/ui/src/ts/right-sidebar/state.ts`).
 *
 * Kept 100% DOM-free so tab lifecycle, layout modes, path splitting, search filtering,
 * and quick-action descriptors can be unit-tested in Node.
 */

import type { AppStateSnapshot, RightSidebarTabId } from "../shared/state.js";
import type { HostKind } from "../shared/types.js";
import { resolveDevToolFileIcon } from "../main-content/messages/asistant/work-group/tool-file-meta.js";
import { extractSummaryItemsFromMessages } from "../main-content/summary-panel/state.js";
import type { UiConversationItem } from "../main-content/messages/shared/types.js";
import type {
  RightSidebarDisplayModel,
  RightSidebarLayoutMode,
  RightSidebarModifiedFileItem,
  RightSidebarQuickAction,
  RightSidebarTab,
  RightSidebarTabKind,
} from "./types.js";

/** Compact desktop viewport threshold matching `left-sidebar/sidebar.ts`. */
export const RIGHT_SIDEBAR_COMPACT_BREAKPOINT_PX = 680;

/** Default docked width (px) for Desktop Right Sidebar. */
export const RIGHT_SIDEBAR_DEFAULT_WIDTH_PX = 520;

/** Minimum docked width (px) when resizing Desktop Right Sidebar. */
export const RIGHT_SIDEBAR_MIN_WIDTH_PX = 320;

type RightSidebarListener = () => void;

export function mapTargetToTabKind(target: RightSidebarTabId): RightSidebarTabKind {
  return target === "files" ? "explorer" : target;
}

export function normalizePath(rawPath: string): string {
  return rawPath.trim().replace(/\\/g, "/").replace(/^\/+/, "");
}

function defaultMetaForTabKind(kind: RightSidebarTabKind): { title: string; iconClass: string } {
  switch (kind) {
    case "explorer":
      return { title: "Open File", iconClass: "icon-right-sidebar-open-file" };
    case "review":
      return { title: "Review", iconClass: "icon-right-sidebar-review" };
    case "terminal":
      return { title: "Terminal", iconClass: "icon-right-sidebar-terminal" };
    case "browser":
      return { title: "Browser", iconClass: "icon-right-sidebar-browser" };
    case "side-chat":
      return { title: "New Side Question", iconClass: "icon-right-sidebar-side-question" };
    case "artifacts":
      return { title: "Artifact", iconClass: "icon-right-sidebar-plan" };
  }
}

class RightSidebarStateManager {
  private searchQuery = "";
  private tabs: RightSidebarTab[] = [];
  private activeTabId: string | null = null;
  private tabSeq = 1;
  private explorerSidebarOpen = true;
  private explorerWidthPx = 220;
  private readonly collapsedDirs = new Set<string>();
  private readonly listeners = new Set<RightSidebarListener>();

  public getSearchQuery(): string {
    return this.searchQuery;
  }

  public setSearchQuery(query: string): void {
    if (this.searchQuery === query) {
      return;
    }
    this.searchQuery = query;
    this.notify();
  }

  public getTabs(): RightSidebarTab[] {
    return this.tabs.map((t) => ({ ...t }));
  }

  public getActiveTabId(): string | null {
    return this.activeTabId;
  }

  public getActiveTab(): RightSidebarTab | null {
    if (!this.activeTabId) return null;
    return this.tabs.find((t) => t.id === this.activeTabId) ?? null;
  }

  public getExplorerSidebarOpen(): boolean {
    return this.explorerSidebarOpen;
  }

  public setExplorerSidebarOpen(open: boolean): void {
    if (this.explorerSidebarOpen === open) {
      return;
    }
    this.explorerSidebarOpen = open;
    this.notify();
  }

  public toggleExplorerSidebar(): boolean {
    this.explorerSidebarOpen = !this.explorerSidebarOpen;
    this.notify();
    return this.explorerSidebarOpen;
  }

  public getExplorerWidthPx(): number {
    return this.explorerWidthPx;
  }

  public setExplorerWidthPx(widthPx: number): void {
    const clamped = Math.max(150, Math.min(360, Math.round(widthPx)));
    if (this.explorerWidthPx === clamped) {
      return;
    }
    this.explorerWidthPx = clamped;
    this.notify();
  }

  public isDirCollapsed(dirPath: string): boolean {
    return this.collapsedDirs.has(normalizePath(dirPath));
  }

  public toggleDirCollapsed(dirPath: string): boolean {
    const norm = normalizePath(dirPath);
    if (this.collapsedDirs.has(norm)) {
      this.collapsedDirs.delete(norm);
    } else {
      this.collapsedDirs.add(norm);
    }
    this.notify();
    return this.collapsedDirs.has(norm);
  }

  public expandDir(dirPath: string): void {
    const norm = normalizePath(dirPath);
    if (this.collapsedDirs.delete(norm)) {
      this.notify();
    }
  }

  public collapseAllDirs(dirPaths: readonly string[]): void {
    let changed = false;
    for (const dir of dirPaths) {
      const norm = normalizePath(dir);
      if (norm && !this.collapsedDirs.has(norm)) {
        this.collapsedDirs.add(norm);
        changed = true;
      }
    }
    if (changed) {
      this.notify();
    }
  }

  /** Opens or focuses a tab in the First Topbar (`right-sidebar/topbar/`). */
  public openTab(opts: {
    kind: RightSidebarTabKind;
    title?: string;
    filePath?: string;
    forceNew?: boolean;
  }): RightSidebarTab {
    const normalizedFile = opts.filePath ? normalizePath(opts.filePath) : undefined;

    if (opts.kind === "explorer") {
      if (normalizedFile) {
        const existingFileTab = this.tabs.find(
          (t) =>
            t.kind === "explorer" &&
            t.filePath &&
            normalizePath(t.filePath).toLowerCase() === normalizedFile.toLowerCase(),
        );
        if (existingFileTab && !opts.forceNew) {
          this.activeTabId = existingFileTab.id;
          this.notify();
          return { ...existingFileTab };
        }

        const active = this.getActiveTab();
        if (active && active.kind === "explorer" && !active.filePath && !opts.forceNew) {
          const split = splitFileAndDirectory(normalizedFile);
          active.filePath = normalizedFile;
          active.title = opts.title ?? (split.fileName || normalizedFile);
          active.fileIconSrc = resolveDevToolFileIcon(normalizedFile);
          this.notify();
          return { ...active };
        }

        const split = splitFileAndDirectory(normalizedFile);
        const created: RightSidebarTab = {
          id: `rs_tab_${this.tabSeq++}`,
          kind: "explorer",
          title: opts.title ?? (split.fileName || normalizedFile),
          iconClass: "icon-right-sidebar-open-file",
          filePath: normalizedFile,
          fileIconSrc: resolveDevToolFileIcon(normalizedFile),
          closable: true,
        };
        this.tabs.push(created);
        this.activeTabId = created.id;
        this.notify();
        return { ...created };
      }

      // Opening Explorer without a pre-selected file (clicking `Open File` from Empty State)
      const existingEmptyExplorer = this.tabs.find((t) => t.kind === "explorer" && !t.filePath);
      if (existingEmptyExplorer && !opts.forceNew) {
        this.activeTabId = existingEmptyExplorer.id;
        this.explorerSidebarOpen = true;
        this.notify();
        return { ...existingEmptyExplorer };
      }

      const defaults = defaultMetaForTabKind("explorer");
      const created: RightSidebarTab = {
        id: `rs_tab_${this.tabSeq++}`,
        kind: "explorer",
        title: opts.title ?? defaults.title,
        iconClass: defaults.iconClass,
        closable: true,
      };
      this.tabs.push(created);
      this.activeTabId = created.id;
      this.explorerSidebarOpen = true;
      this.notify();
      return { ...created };
    }

    if (opts.kind === "artifacts") {
      if (normalizedFile) {
        const existingArtifactTab = this.tabs.find(
          (t) =>
            t.kind === "artifacts" &&
            t.filePath &&
            normalizePath(t.filePath).toLowerCase() === normalizedFile.toLowerCase(),
        );
        if (existingArtifactTab && !opts.forceNew) {
          this.activeTabId = existingArtifactTab.id;
          this.notify();
          return { ...existingArtifactTab };
        }
      } else if (!opts.forceNew && opts.title) {
        const existingByTitle = this.tabs.find(
          (t) => t.kind === "artifacts" && t.title.toLowerCase() === opts.title!.toLowerCase(),
        );
        if (existingByTitle) {
          this.activeTabId = existingByTitle.id;
          this.notify();
          return { ...existingByTitle };
        }
      }

      const lowerPath = (normalizedFile ?? opts.title ?? "").toLowerCase();
      const iconClass =
        lowerPath.includes("walkthrough") || lowerPath.includes("summary.md")
          ? "icon-right-sidebar-walkthrough"
          : "icon-right-sidebar-plan";
      const defaults = defaultMetaForTabKind("artifacts");
      const created: RightSidebarTab = {
        id: `rs_tab_${this.tabSeq++}`,
        kind: "artifacts",
        title: opts.title ?? defaults.title,
        iconClass,
        filePath: normalizedFile,
        closable: true,
      };
      this.tabs.push(created);
      this.activeTabId = created.id;
      this.notify();
      return { ...created };
    }

    if (!opts.forceNew) {
      const existing = this.tabs.find((t) => t.kind === opts.kind);
      if (existing) {
        this.activeTabId = existing.id;
        this.notify();
        return { ...existing };
      }
    }

    const defaults = defaultMetaForTabKind(opts.kind);
    const created: RightSidebarTab = {
      id: `rs_tab_${this.tabSeq++}`,
      kind: opts.kind,
      title: opts.title ?? defaults.title,
      iconClass: defaults.iconClass,
      closable: true,
    };
    this.tabs.push(created);
    this.activeTabId = created.id;
    this.notify();
    return { ...created };
  }

  /** Opens a file from the Explorer tree inside the active `"explorer"` tab. */
  public openFileInActiveTab(filePath: string): RightSidebarTab {
    const normalized = normalizePath(filePath);
    const split = splitFileAndDirectory(normalized);
    const active = this.getActiveTab();
    if (active && active.kind === "explorer") {
      // If another tab already owns this file, focus it; otherwise update active explorer tab.
      const duplicate = this.tabs.find(
        (t) =>
          t.id !== active.id &&
          t.kind === "explorer" &&
          t.filePath &&
          normalizePath(t.filePath).toLowerCase() === normalized.toLowerCase(),
      );
      if (duplicate) {
        this.activeTabId = duplicate.id;
        this.notify();
        return { ...duplicate };
      }

      active.filePath = normalized;
      active.title = split.fileName || normalized;
      active.fileIconSrc = resolveDevToolFileIcon(normalized);
      this.notify();
      return { ...active };
    }

    return this.openTab({ kind: "explorer", filePath: normalized });
  }

  public selectTab(tabId: string): void {
    if (this.activeTabId === tabId) {
      return;
    }
    if (!this.tabs.some((t) => t.id === tabId)) {
      return;
    }
    this.activeTabId = tabId;
    this.notify();
  }

  /** Updates the visible tab title in the First Topbar without recreating the tab. */
  public updateTabTitle(tabId: string, title: string): void {
    const clean = title.trim();
    if (!clean) {
      return;
    }
    const tab = this.tabs.find((t) => t.id === tabId);
    if (!tab || tab.title === clean) {
      return;
    }
    tab.title = clean;
    this.notify();
  }

  /** Clicking `+` in the Tabbar keeps existing tabs intact and shows the Empty State. */
  public showEmptyState(): void {
    if (this.activeTabId === null) {
      return;
    }
    this.activeTabId = null;
    this.notify();
  }

  public closeTab(tabId: string): void {
    const idx = this.tabs.findIndex((t) => t.id === tabId);
    if (idx === -1) {
      return;
    }
    this.tabs.splice(idx, 1);
    if (this.activeTabId === tabId) {
      const nextTab = this.tabs[idx] ?? this.tabs[idx - 1] ?? null;
      this.activeTabId = nextTab ? nextTab.id : null;
    }
    this.notify();
  }

  public closeOtherTabs(keepTabId: string): void {
    const target = this.tabs.find((t) => t.id === keepTabId);
    if (!target) {
      return;
    }
    this.tabs = [target];
    this.activeTabId = target.id;
    this.notify();
  }

  public reset(): void {
    this.searchQuery = "";
    this.tabs = [];
    this.activeTabId = null;
    this.explorerSidebarOpen = true;
    this.collapsedDirs.clear();
    this.notify();
  }

  public subscribe(listener: RightSidebarListener): () => void {
    this.listeners.add(listener);
    return () => {
      this.listeners.delete(listener);
    };
  }

  private notify(): void {
    for (const listener of this.listeners) {
      listener();
    }
  }
}

export const rightSidebarState = new RightSidebarStateManager();

/** Resolves whether `#right-sidebar` is hidden, docked (`desktop`), or overlay drawer. */
export function resolveRightSidebarLayoutMode(opts: {
  hostKind: HostKind;
  rightSidebarOpen: boolean;
  viewportWidthPx: number;
}): RightSidebarLayoutMode {
  if (!opts.rightSidebarOpen) {
    return "hidden";
  }
  if (
    opts.hostKind === "desktop" &&
    (opts.viewportWidthPx <= 0 || opts.viewportWidthPx > RIGHT_SIDEBAR_COMPACT_BREAKPOINT_PX)
  ) {
    return "docked";
  }
  return "overlay";
}

/** Splits a file path into `fileName` and normalized `dirPath` for muted directory subtitles. */
export function splitFileAndDirectory(rawPath: string): { fileName: string; dirPath: string } {
  const normalized = rawPath.trim().replace(/\\/g, "/");
  const lastSlash = normalized.lastIndexOf("/");
  if (lastSlash < 0) {
    return { fileName: normalized, dirPath: "" };
  }
  return {
    fileName: normalized.slice(lastSlash + 1),
    dirPath: normalized.slice(0, lastSlash),
  };
}

/** Builds the complete Right Sidebar view model (Tabbar, Empty State, Artifacts, Modified Files). */
export function buildRightSidebarDisplayModel(
  snapshot: AppStateSnapshot,
  messageItems: readonly UiConversationItem[],
  viewportWidthPx: number,
  searchQuery: string = rightSidebarState.getSearchQuery(),
): RightSidebarDisplayModel {
  const layoutMode = resolveRightSidebarLayoutMode({
    hostKind: snapshot.hostKind,
    rightSidebarOpen: snapshot.rightSidebarOpen,
    viewportWidthPx,
  });

  const tabs = rightSidebarState.getTabs();
  const activeTabId = rightSidebarState.getActiveTabId();
  const activeTab = activeTabId ? (tabs.find((t) => t.id === activeTabId) ?? null) : null;

  const extracted = extractSummaryItemsFromMessages(messageItems);
  const query = searchQuery.trim().toLowerCase();

  const allModifiedFiles: RightSidebarModifiedFileItem[] = extracted.modifiedFiles.map((file) => {
    const split = splitFileAndDirectory(file.path);
    return {
      path: file.path,
      fileName: split.fileName || file.fileName,
      dirPath: split.dirPath,
      insertions: file.insertions,
      deletions: file.deletions,
      status: file.status,
    };
  });

  const filteredArtifacts = query
    ? extracted.artifacts.filter(
        (art) => art.title.toLowerCase().includes(query) || art.path.toLowerCase().includes(query),
      )
    : extracted.artifacts;

  const filteredModifiedFiles = query
    ? allModifiedFiles.filter(
        (file) =>
          file.fileName.toLowerCase().includes(query) ||
          file.dirPath.toLowerCase().includes(query) ||
          file.path.toLowerCase().includes(query),
      )
    : allModifiedFiles;

  const quickActions: RightSidebarQuickAction[] = [
    {
      id: "review",
      label: "Review",
      iconClass: "icon-right-sidebar-review",
      isActive: activeTab?.kind === "review",
    },
    {
      id: "files",
      label: "Open File",
      iconClass: "icon-right-sidebar-open-file",
      isActive: activeTab?.kind === "explorer",
    },
    {
      id: "terminal",
      label: "Terminal",
      iconClass: "icon-right-sidebar-terminal",
      isActive: activeTab?.kind === "terminal",
    },
    {
      id: "browser",
      label: "Browser",
      iconClass: "icon-right-sidebar-browser",
      isActive: activeTab?.kind === "browser",
    },
    {
      id: "side-chat",
      label: "Side Question",
      iconClass: "icon-right-sidebar-side-question",
      isActive: activeTab?.kind === "side-chat",
    },
  ];

  return {
    hostKind: snapshot.hostKind,
    isOpen: layoutMode !== "hidden",
    layoutMode,
    tabs,
    activeTabId: activeTab ? activeTab.id : null,
    activeTab,
    isEmptyState: activeTab === null,
    explorerSidebarOpen: rightSidebarState.getExplorerSidebarOpen(),
    searchQuery,
    quickActions,
    artifacts: filteredArtifacts,
    totalArtifactCount: extracted.artifacts.length,
    modifiedFiles: filteredModifiedFiles,
    totalModifiedCount: allModifiedFiles.length,
  };
}
