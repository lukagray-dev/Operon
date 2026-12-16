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
import { clearReadTarget, invalidateEditor } from "../exp-editor/expEditor.js";
import type { WorkspaceEntryDto } from "./types.js";

// Object identity invalidates late pages when a workspace changes mid-request.
interface Directory {
  entries?: WorkspaceEntryDto[];
  error?: string;
}
const directories = new Map<string, Directory>();
const expanded = new Set<string>();
let workspaceKey = "";
let lastSelection: string | undefined;
let scrollTop = 0;
let revealPath: string | undefined;
let onExplorerCacheUpdated: (() => void) | null = null;

function createIcon(iconClass: string): HTMLSpanElement {
  const icon = document.createElement("span");
  icon.className = `ui-icon ${iconClass}`;
  icon.setAttribute("aria-hidden", "true");
  return icon;
}

/** Re-render when an expanded folder receives its entries. */
export function setExplorerCacheUpdateListener(listener: (() => void) | null): void {
  onExplorerCacheUpdated = listener;
}

export function refreshExplorerWorkspace(force = false): void {
  const key = JSON.stringify([appState.getActiveSessionId(), appState.getActiveWorkspaceDir()]);
  if (key !== workspaceKey) {
    workspaceKey = key;
    expanded.clear();
    lastSelection = undefined;
    revealPath = undefined;
    scrollTop = 0;
    directories.clear();
    invalidateEditor();
  } else if (force) {
    directories.clear();
    invalidateEditor();
    onExplorerCacheUpdated?.();
  }
}

// Mark all ancestors before fetching the first page. Each completed level
// then mounts the next one, including folders never opened manually.
function revealTreePath(path: string, directory: boolean): void {
  refreshExplorerWorkspace();
  revealPath = path;
  const parts = path.split("/").filter(Boolean);
  if (!directory) parts.pop();
  for (let i = 1; i <= parts.length; i++) expanded.add(parts.slice(0, i).join("/"));
}

export function revealDirectory(path: string): void {
  revealTreePath(path, true);
  if (!path) scrollTop = 0;
  onExplorerCacheUpdated?.();
}

export function revealFile(path: string): void {
  revealTreePath(path, false);
  lastSelection = path;
}

function appendTreeNodes(
  container: HTMLElement,
  path: string,
  depth: number,
  activeFilePath?: string,
): void {
  const session = appState.getActiveSessionId();
  if (!session) {
    container.textContent = "Open a Work session to browse files.";
    return;
  }
  let dir = directories.get(path);
  if (!dir) {
    const request: Directory = {};
    directories.set(path, request);
    dir = request;
    const current = () => directories.get(path) === request;
    void fetchWorkspaceTreeEntriesIpc(session, path, current)
      .then((entries) => {
        request.entries = entries;
      })
      .catch((error) => {
        request.error = String(error);
      })
      .finally(() => {
        if (current()) onExplorerCacheUpdated?.();
      });
  }
  if (!dir.entries?.length) {
    const note = document.createElement(dir.error ? "button" : "div");
    note.className = "explorer-empty-note";
    note.style.paddingLeft = String(10 + depth * 14) + "px";
    note.textContent = dir.error
      ? dir.error + " - Retry"
      : dir.entries
        ? "Empty folder"
        : "Loading...";
    if (dir.error)
      note.onclick = () => {
        directories.delete(path);
        onExplorerCacheUpdated?.();
      };
    container.append(note);
    return;
  }
  for (const entry of dir.entries) {
    const node = { ...entry, name: entry.path.split("/").pop()! };
    if (node.kind === "directory") {
      const collapsed = !expanded.has(node.path);
      const row = document.createElement("button");
      row.type = "button";
      row.className = "explorer-tree-row is-directory";
      row.setAttribute("aria-expanded", String(!collapsed));
      if (node.path === revealPath) row.dataset.reveal = "true";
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
        if (collapsed) expanded.add(node.path);
        else expanded.delete(node.path);
        onExplorerCacheUpdated?.();
      });

      container.appendChild(row);
      if (!collapsed) {
        appendTreeNodes(container, node.path, depth + 1, activeFilePath);
      }
      continue;
    }

    const isSelected = activeFilePath === node.path;
    const row = document.createElement("button");
    row.type = "button";
    row.className = `explorer-tree-row is-file ${isSelected ? "is-selected" : ""}`;
    if (node.path === revealPath) row.dataset.reveal = "true";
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
      clearReadTarget();
      rightSidebarState.openTab({ kind: "explorer", filePath: node.path });
    });

    container.appendChild(row);
  }
}

/** Renders the left-hand Explorer Sidebar tree pane inside `parent`. */
export function renderExplorerSidebar(
  parent: HTMLElement | DocumentFragment,
  workspaceDir: string | null,
  activeFilePath: string | undefined,
): void {
  refreshExplorerWorkspace();
  if (activeFilePath && lastSelection !== activeFilePath) revealFile(activeFilePath);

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
    expanded.clear();
    revealPath = undefined;
    onExplorerCacheUpdated?.();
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
  } else {
    appendTreeNodes(treeContainer, "", 0, activeFilePath);
    treeContainer.onscroll = () => {
      if (treeContainer.isConnected) scrollTop = treeContainer.scrollTop;
    };
    requestAnimationFrame(() => {
      if (!treeContainer.isConnected) return;
      treeContainer.scrollTop = scrollTop;
      const requested = treeContainer.querySelector("[data-reveal]");
      if (requested) {
        requested.scrollIntoView({ block: "nearest" });
        revealPath = undefined;
      }
    });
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
