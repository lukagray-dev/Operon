/**
 * Explorer Left Sidebar Tree Renderer
 * (`apps/ui/src/ts/right-sidebar/main-content/explorer/exp-sidebar/expSidebar.ts`).
 *
 * Renders the collapsible, resizable VS Code-style workspace tree on the left side
 * of an active `"explorer"` tab (`Workspace > folders > files` with dev-tools icons).
 */

import { resolveDevToolFileIcon } from "../../../../main-content/messages/asistant/work-group/tool-file-meta.js";
import { appState } from "../../../../shared/state.js";
import { resolveWorkspaceLabel } from "../../../second-topbar/secondTopbar.js";
import { rightSidebarState } from "../../../state.js";
import { fetchWorkspaceTreeEntriesIpc } from "./ipc.js";
import { buildExplorerTree, collectAllDirectoryPaths } from "./state.js";
import type { ExplorerTreeNode, ExplorerWorkspaceCache } from "./types.js";

const cache: ExplorerWorkspaceCache = {
  workspaceDir: null,
  loading: false,
  error: null,
  nodes: [],
};

let loadSeq = 0;
let onExplorerCacheUpdated: (() => void) | null = null;

function createIcon(iconClass: string): HTMLSpanElement {
  const icon = document.createElement("span");
  icon.className = `ui-icon ${iconClass}`;
  icon.setAttribute("aria-hidden", "true");
  return icon;
}

/** Registers a callback fired when async `workspace.list_entries` completes. */
export function setExplorerCacheUpdateListener(listener: (() => void) | null): void {
  onExplorerCacheUpdated = listener;
}

/** Triggers a workspace tree refresh via `workspace.list_entries`. */
export function refreshExplorerWorkspace(force = false): void {
  const workspaceDir = appState.getActiveWorkspaceDir();
  if (!workspaceDir) {
    cache.workspaceDir = null;
    cache.loading = false;
    cache.error = null;
    cache.nodes = [];
    return;
  }

  if (!force && cache.workspaceDir === workspaceDir && (cache.loading || cache.nodes.length > 0)) {
    return;
  }

  const seq = ++loadSeq;
  cache.workspaceDir = workspaceDir;
  cache.loading = true;
  cache.error = null;

  void fetchWorkspaceTreeEntriesIpc(workspaceDir)
    .then((entries) => {
      if (seq !== loadSeq) return;
      cache.loading = false;
      cache.error = null;
      cache.nodes = buildExplorerTree(entries);
      onExplorerCacheUpdated?.();
    })
    .catch((err) => {
      if (seq !== loadSeq) return;
      cache.loading = false;
      cache.error = err instanceof Error ? err.message : String(err);
      cache.nodes = [];
      onExplorerCacheUpdated?.();
    });
}

function appendTreeNodes(
  container: HTMLElement,
  nodes: readonly ExplorerTreeNode[],
  depth: number,
  activeFilePath: string | undefined,
): void {
  for (const node of nodes) {
    if (node.kind === "directory") {
      const collapsed = rightSidebarState.isDirCollapsed(node.path);
      const row = document.createElement("button");
      row.type = "button";
      row.className = "explorer-tree-row is-directory";
      row.style.paddingLeft = `${10 + depth * 14}px`;
      row.title = node.path;

      row.appendChild(
        createIcon(
          collapsed ? "icon-right-sidebar-chevron-right" : "icon-right-sidebar-chevron-down",
        ),
      );
      row.appendChild(
        createIcon(collapsed ? "icon-right-sidebar-folder" : "icon-right-sidebar-folder-open"),
      );

      const name = document.createElement("span");
      name.className = "explorer-tree-label";
      name.textContent = node.name;
      row.appendChild(name);

      row.addEventListener("click", () => {
        rightSidebarState.toggleDirCollapsed(node.path);
      });

      container.appendChild(row);
      if (!collapsed && node.children.length > 0) {
        appendTreeNodes(container, node.children, depth + 1, activeFilePath);
      }
      continue;
    }

    const isSelected =
      Boolean(activeFilePath) && activeFilePath!.toLowerCase() === node.path.toLowerCase();
    const row = document.createElement("button");
    row.type = "button";
    row.className = `explorer-tree-row is-file ${isSelected ? "is-selected" : ""}`;
    row.style.paddingLeft = `${24 + depth * 14}px`;
    row.title = node.path;

    const iconSrc = resolveDevToolFileIcon(node.path);
    if (iconSrc) {
      const img = document.createElement("img");
      img.className = "explorer-tree-file-icon";
      img.src = iconSrc;
      img.alt = "";
      img.setAttribute("aria-hidden", "true");
      row.appendChild(img);
    } else {
      row.appendChild(createIcon("icon-right-sidebar-open-file"));
    }

    const name = document.createElement("span");
    name.className = "explorer-tree-label";
    name.textContent = node.name;
    row.appendChild(name);

    row.addEventListener("click", () => {
      rightSidebarState.openFileInActiveTab(node.path);
    });

    container.appendChild(row);
  }
}

/** Renders the left-hand Explorer Sidebar tree pane inside `parent`. */
export function renderExplorerSidebar(
  parent: HTMLElement,
  workspaceDir: string | null,
  activeFilePath: string | undefined,
): void {
  if (workspaceDir && cache.workspaceDir !== workspaceDir) {
    refreshExplorerWorkspace(false);
  }

  const pane = document.createElement("aside");
  pane.className = "explorer-pane";
  pane.setAttribute("aria-label", "Workspace Explorer");
  const widthPx = rightSidebarState.getExplorerWidthPx();
  pane.style.width = `${widthPx}px`;

  const header = document.createElement("div");
  header.className = "explorer-pane-header";

  const title = document.createElement("span");
  title.className = "explorer-pane-title";
  title.textContent = resolveWorkspaceLabel(workspaceDir);
  title.title = workspaceDir ?? "No workspace folder";
  header.appendChild(title);

  const actions = document.createElement("div");
  actions.className = "explorer-pane-actions";

  const collapseBtn = document.createElement("button");
  collapseBtn.type = "button";
  collapseBtn.className = "explorer-icon-btn";
  collapseBtn.title = "Collapse All Folders";
  collapseBtn.setAttribute("aria-label", "Collapse All Folders");
  collapseBtn.appendChild(createIcon("icon-right-sidebar-collapse-all"));
  collapseBtn.addEventListener("click", () => {
    rightSidebarState.collapseAllDirs(collectAllDirectoryPaths(cache.nodes));
  });
  actions.appendChild(collapseBtn);

  const refreshBtn = document.createElement("button");
  refreshBtn.type = "button";
  refreshBtn.className = "explorer-icon-btn";
  refreshBtn.title = "Refresh Explorer";
  refreshBtn.setAttribute("aria-label", "Refresh Explorer");
  refreshBtn.appendChild(createIcon("icon-right-sidebar-refresh"));
  refreshBtn.addEventListener("click", () => {
    refreshExplorerWorkspace(true);
  });
  actions.appendChild(refreshBtn);

  header.appendChild(actions);
  pane.appendChild(header);

  const treeContainer = document.createElement("div");
  treeContainer.className = "explorer-tree-scroll";

  if (!workspaceDir) {
    const empty = document.createElement("div");
    empty.className = "explorer-empty-note";
    empty.textContent = "No project workspace open for this session.";
    treeContainer.appendChild(empty);
  } else if (cache.loading && cache.nodes.length === 0) {
    const loading = document.createElement("div");
    loading.className = "explorer-empty-note";
    loading.textContent = "Loading workspace files...";
    treeContainer.appendChild(loading);
  } else if (cache.error) {
    const errEl = document.createElement("div");
    errEl.className = "explorer-empty-note";
    errEl.textContent = cache.error;
    treeContainer.appendChild(errEl);
  } else if (cache.nodes.length === 0) {
    const empty = document.createElement("div");
    empty.className = "explorer-empty-note";
    empty.textContent = "Workspace folder is empty.";
    treeContainer.appendChild(empty);
  } else {
    appendTreeNodes(treeContainer, cache.nodes, 0, activeFilePath);
  }

  pane.appendChild(treeContainer);

  const resizeHandle = document.createElement("div");
  resizeHandle.className = "explorer-resize-handle";
  resizeHandle.setAttribute("aria-hidden", "true");
  resizeHandle.addEventListener("mousedown", (event: MouseEvent) => {
    event.preventDefault();
    const startX = event.clientX;
    const startW = pane.getBoundingClientRect().width || widthPx;
    resizeHandle.classList.add("resizing");
    document.body.style.cursor = "ew-resize";

    const onMove = (moveEvt: MouseEvent) => {
      const nextW = Math.max(150, Math.min(360, startW + (moveEvt.clientX - startX)));
      pane.style.width = `${nextW}px`;
    };
    const onUp = (upEvt: MouseEvent) => {
      resizeHandle.classList.remove("resizing");
      document.body.style.cursor = "";
      window.removeEventListener("mousemove", onMove);
      window.removeEventListener("mouseup", onUp);
      rightSidebarState.setExplorerWidthPx(startW + (upEvt.clientX - startX));
    };
    window.addEventListener("mousemove", onMove);
    window.addEventListener("mouseup", onUp);
  });
  pane.appendChild(resizeHandle);

  parent.appendChild(pane);
}
