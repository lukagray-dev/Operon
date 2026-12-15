/**
 * Review Left Explorer Sidebar (`apps/ui/src/ts/right-sidebar/main-content/review/rev-explorer/revExplorer.ts`).
 *
 * Follows the exact hierarchical layout of `explorer/exp-sidebar/expSidebar.ts`,
 * scoped strictly to changed/edited files (`Changes` tree) with dev-tool file icons,
 * git change badges (`M` / `U` / `A`), collapse-all, optional search filter, and drag resize.
 */

import { resolveDevToolFileIcon } from "../../../../main-content/messages/asistant/work-group/tool-file-meta.js";
import { buildExplorerTree, collectAllDirectoryPaths } from "../../explorer/exp-sidebar/state.js";
import type { ExplorerTreeNode } from "../../explorer/exp-sidebar/types.js";
import { reviewState } from "../state.js";
import type { ReviewDisplayModel, ReviewFileChange } from "../types.js";

function createIcon(iconClass: string): HTMLSpanElement {
  const icon = document.createElement("span");
  icon.className = `ui-icon ${iconClass}`;
  icon.setAttribute("aria-hidden", "true");
  return icon;
}

function appendReviewTreeNodes(
  container: HTMLElement,
  nodes: readonly ExplorerTreeNode[],
  depth: number,
  activeFilePath: string | null,
  changeMap: ReadonlyMap<string, ReviewFileChange>,
): void {
  for (const node of nodes) {
    if (node.kind === "directory") {
      const collapsed = reviewState.isDirCollapsed(node.path);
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
        reviewState.toggleDirCollapsed(node.path);
      });
      container.appendChild(row);

      if (!collapsed && node.children.length > 0) {
        appendReviewTreeNodes(container, node.children, depth + 1, activeFilePath, changeMap);
      }
      continue;
    }

    const change = changeMap.get(node.path);
    const isActive = Boolean(activeFilePath) && activeFilePath! === node.path;

    const row = document.createElement("button");
    row.type = "button";
    row.className = `explorer-tree-row is-file rev-explorer-file-row ${isActive ? "is-selected" : ""}`;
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

    if (change) {
      const badge = document.createElement("span");
      badge.className = `rev-explorer-badge is-${change.badge.toLowerCase()}`;
      badge.textContent = change.badge;
      badge.title =
        change.status ??
        (change.badge === "U"
          ? `Untracked (+${change.insertions})`
          : `Modified (+${change.insertions} -${change.deletions})`);
      row.appendChild(badge);
    }

    row.addEventListener("click", () => {
      reviewState.selectFile(change?.path ?? node.path);
    });
    container.appendChild(row);
  }
}

/** Renders the left-hand Review Explorer tree (`Changes`) matching `explorer/exp-sidebar`. */
export function renderRevExplorer(parent: HTMLElement, model: ReviewDisplayModel): void {
  if (!model.sidebarOpen) {
    return;
  }

  const pane = document.createElement("aside");
  pane.className = "explorer-pane rev-explorer-pane";
  pane.setAttribute("aria-label", "Changed Files Explorer");
  pane.style.width = `${model.sidebarWidthPx}px`;

  const header = document.createElement("div");
  header.className = "explorer-pane-header";

  const titleWrap = document.createElement("div");
  titleWrap.className = "explorer-pane-title-wrap";

  const title = document.createElement("span");
  title.className = "explorer-pane-title";
  title.textContent = "Changes";
  titleWrap.appendChild(title);

  if (model.allScopeFilesCount > 0) {
    const countPill = document.createElement("span");
    countPill.className = "explorer-pane-count-pill";
    countPill.textContent = String(model.allScopeFilesCount);
    titleWrap.appendChild(countPill);
  }
  header.appendChild(titleWrap);

  const treeNodes = buildExplorerTree(
    model.files.map((f) => ({ path: f.path, kind: "file" as const })),
  );

  const actions = document.createElement("div");
  actions.className = "explorer-pane-actions";

  const collapseBtn = document.createElement("button");
  collapseBtn.type = "button";
  collapseBtn.className = "explorer-icon-btn";
  collapseBtn.title = "Collapse All Folders";
  collapseBtn.setAttribute("aria-label", "Collapse All Folders");
  collapseBtn.appendChild(createIcon("icon-right-sidebar-collapse-all"));
  collapseBtn.addEventListener("click", () => {
    reviewState.collapseAllDirs(collectAllDirectoryPaths(treeNodes));
  });
  actions.appendChild(collapseBtn);

  header.appendChild(actions);
  pane.appendChild(header);

  if (model.searchOpen) {
    const searchWrap = document.createElement("div");
    searchWrap.className = "rev-explorer-filter-wrap";

    const filterInput = document.createElement("input");
    filterInput.id = "rev-explorer-filter-input";
    filterInput.type = "text";
    filterInput.className = "rev-explorer-filter-input";
    filterInput.placeholder = "Filter changed files...";
    filterInput.setAttribute("aria-label", "Filter changed files");
    filterInput.value = model.searchQuery;
    filterInput.autocomplete = "off";
    filterInput.spellcheck = false;
    filterInput.addEventListener("input", () => {
      reviewState.setSearchQuery(filterInput.value);
    });

    searchWrap.appendChild(filterInput);
    pane.appendChild(searchWrap);
  }

  const treeScroll = document.createElement("div");
  treeScroll.className = "explorer-tree-scroll";

  if (model.files.length === 0) {
    const empty = document.createElement("div");
    empty.className = "explorer-empty-note";
    empty.textContent = model.searchQuery.trim()
      ? "No matching changed files."
      : "No modified files in this scope yet.";
    treeScroll.appendChild(empty);
  } else {
    const changeMap = new Map<string, ReviewFileChange>();
    for (const file of model.files) {
      changeMap.set(file.path.replace(/^\/+/, ""), file);
    }
    appendReviewTreeNodes(
      treeScroll,
      treeNodes,
      0,
      model.selectedFile?.path.replace(/^\/+/, "") ?? null,
      changeMap,
    );
  }

  pane.appendChild(treeScroll);

  const resizeHandle = document.createElement("div");
  resizeHandle.className = "explorer-resize-handle";
  resizeHandle.setAttribute("aria-hidden", "true");
  resizeHandle.addEventListener("mousedown", (event: MouseEvent) => {
    event.preventDefault();
    const startX = event.clientX;
    const startW = pane.getBoundingClientRect().width || model.sidebarWidthPx;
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
      reviewState.setSidebarWidthPx(startW + (upEvt.clientX - startX));
    };
    window.addEventListener("mousemove", onMove);
    window.addEventListener("mouseup", onUp);
  });
  pane.appendChild(resizeHandle);

  parent.appendChild(pane);
}
