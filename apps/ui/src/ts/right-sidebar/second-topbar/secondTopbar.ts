/**
 * Shared Second Topbar Controller (`apps/ui/src/ts/right-sidebar/second-topbar/secondTopbar.ts`).
 *
 * Displayed immediately below the First Topbar (`right-sidebar/topbar/`) whenever a tab
 * is active (hidden in Empty State). Adapts cleanly per tab kind:
 * - `"explorer"`: Breadcrumb path (`Workspace > crates > ... > file`) + Explorer toggle,
 *   Refresh, and `⋮` context menu (`Copy Path`, `Close Tab`, `Close Other Tabs`).
 * - `"side-chat"`, `"review"`, `"terminal"`, `"browser"`: Contextual heading/controls.
 */

import { copyTextToClipboard } from "../../main-content/messages/markdown/markdown.js";
import { resolveDevToolFileIcon } from "../../main-content/messages/asistant/work-group/tool-file-meta.js";
import { appState } from "../../shared/state.js";
import { rightSidebarState } from "../state.js";
import type {
  RightSidebarDisplayModel,
  RightSidebarTab,
  SecondTopbarBreadcrumb,
} from "../types.js";

let secondOverflowMenuEl: HTMLElement | null = null;

/** Dismisses any floating `⋮` menu opened from `#right-sidebar-second-topbar`. */
export function dismissSecondTopbarMenu(): void {
  if (secondOverflowMenuEl) {
    secondOverflowMenuEl.remove();
    secondOverflowMenuEl = null;
  }
  const btn = document.getElementById("btn-second-topbar-more");
  btn?.classList.remove("active");
  btn?.setAttribute("aria-expanded", "false");
}

function createIcon(iconClass: string): HTMLSpanElement {
  const icon = document.createElement("span");
  icon.className = `ui-icon ${iconClass}`;
  icon.setAttribute("aria-hidden", "true");
  return icon;
}

/** Extracts workspace display name from a workspace path. */
export function resolveWorkspaceLabel(workspaceDir: string | null): string {
  if (!workspaceDir || !workspaceDir.trim()) {
    return "Workspace";
  }
  const clean = workspaceDir.trim().replace(/[\\/]+$/, "");
  const parts = clean.split(/[/\\]/).filter(Boolean);
  return parts.length > 0 ? parts[parts.length - 1] : "Workspace";
}

/** Builds breadcrumb segments for the active Explorer/Editor tab. */
export function buildExplorerBreadcrumbs(
  workspaceDir: string | null,
  filePath: string | undefined,
): SecondTopbarBreadcrumb[] {
  const rootLabel = resolveWorkspaceLabel(workspaceDir);
  const crumbs: SecondTopbarBreadcrumb[] = [{ label: rootLabel, path: "", isFile: false }];

  if (!filePath || !filePath.trim()) {
    return crumbs;
  }

  const normalized = filePath.trim().replace(/\\/g, "/").replace(/^\/+/, "");
  const parts = normalized.split("/").filter(Boolean);
  let accum = "";

  parts.forEach((part, idx) => {
    accum = accum ? `${accum}/${part}` : part;
    const isFile = idx === parts.length - 1;
    crumbs.push({
      label: part,
      path: accum,
      isFile,
      fileIconSrc: isFile ? resolveDevToolFileIcon(normalized) : null,
    });
  });

  return crumbs;
}

function openSecondTopbarMenu(
  anchorBtn: HTMLButtonElement,
  tab: RightSidebarTab,
  model: RightSidebarDisplayModel,
): void {
  if (secondOverflowMenuEl) {
    dismissSecondTopbarMenu();
    return;
  }

  const menu = document.createElement("div");
  menu.className = "right-sidebar-more-menu";
  menu.setAttribute("role", "menu");

  if (tab.filePath) {
    const copyBtn = document.createElement("button");
    copyBtn.type = "button";
    copyBtn.className = "right-sidebar-more-item";
    copyBtn.setAttribute("role", "menuitem");
    copyBtn.appendChild(createIcon("icon-right-sidebar-copy"));
    const label = document.createElement("span");
    label.textContent = "Copy Relative Path";
    copyBtn.appendChild(label);
    copyBtn.addEventListener("click", (event) => {
      event.stopPropagation();
      dismissSecondTopbarMenu();
      void copyTextToClipboard(tab.filePath!);
    });
    menu.appendChild(copyBtn);
  }

  if (model.tabs.length > 1) {
    const closeOthersBtn = document.createElement("button");
    closeOthersBtn.type = "button";
    closeOthersBtn.className = "right-sidebar-more-item";
    closeOthersBtn.setAttribute("role", "menuitem");
    closeOthersBtn.appendChild(createIcon("icon-right-sidebar-close"));
    const label = document.createElement("span");
    label.textContent = "Close Other Tabs";
    closeOthersBtn.appendChild(label);
    closeOthersBtn.addEventListener("click", (event) => {
      event.stopPropagation();
      dismissSecondTopbarMenu();
      rightSidebarState.closeOtherTabs(tab.id);
    });
    menu.appendChild(closeOthersBtn);
  }

  const closeTabBtn = document.createElement("button");
  closeTabBtn.type = "button";
  closeTabBtn.className = "right-sidebar-more-item";
  closeTabBtn.setAttribute("role", "menuitem");
  closeTabBtn.appendChild(createIcon("icon-right-sidebar-close"));
  const closeLabel = document.createElement("span");
  closeLabel.textContent = "Close Tab";
  closeTabBtn.appendChild(closeLabel);
  closeTabBtn.addEventListener("click", (event) => {
    event.stopPropagation();
    dismissSecondTopbarMenu();
    rightSidebarState.closeTab(tab.id);
  });
  menu.appendChild(closeTabBtn);

  menu.addEventListener("click", (event) => {
    event.stopPropagation();
  });

  document.body.appendChild(menu);
  secondOverflowMenuEl = menu;
  anchorBtn.classList.add("active");
  anchorBtn.setAttribute("aria-expanded", "true");

  const anchorRect = anchorBtn.getBoundingClientRect();
  const menuRect = menu.getBoundingClientRect();
  const margin = 8;
  const left = Math.max(
    margin,
    Math.min(
      window.innerWidth - (menuRect.width || 176) - margin,
      anchorRect.right - (menuRect.width || 176),
    ),
  );
  const top = Math.max(
    margin,
    Math.min(window.innerHeight - (menuRect.height || 80) - margin, anchorRect.bottom + 6),
  );
  menu.style.left = `${Math.round(left)}px`;
  menu.style.top = `${Math.round(top)}px`;
}

/**
 * Renders the shared Second Topbar inside `#right-sidebar-second-topbar`.
 * Automatically hides when the Right Sidebar is showing its Empty State.
 */
export function renderRightSidebarSecondTopbar(
  container: HTMLElement,
  model: RightSidebarDisplayModel,
  onRefreshExplorer: () => void,
): void {
  const tab = model.activeTab;
  if (!tab || model.isEmptyState) {
    dismissSecondTopbarMenu();
    container.hidden = true;
    container.replaceChildren();
    return;
  }

  container.hidden = false;
  container.replaceChildren();

  const left = document.createElement("div");
  left.className = "second-topbar-left";

  if (tab.kind === "explorer") {
    const breadcrumbs = buildExplorerBreadcrumbs(appState.getActiveWorkspaceDir(), tab.filePath);
    const nav = document.createElement("nav");
    nav.className = "second-topbar-breadcrumbs";
    nav.setAttribute("aria-label", "File path");

    breadcrumbs.forEach((crumb, index) => {
      if (index > 0) {
        const sep = document.createElement("span");
        sep.className = "ui-icon icon-right-sidebar-chevron-right second-topbar-crumb-sep";
        sep.setAttribute("aria-hidden", "true");
        nav.appendChild(sep);
      }

      const itemBtn = document.createElement("button");
      itemBtn.type = "button";
      itemBtn.className = `second-topbar-crumb ${crumb.isFile ? "is-file" : ""}`;
      itemBtn.title = crumb.path || crumb.label;

      if (crumb.isFile) {
        if (crumb.fileIconSrc) {
          const img = document.createElement("img");
          img.className = "second-topbar-file-icon";
          img.src = crumb.fileIconSrc;
          img.alt = "";
          img.setAttribute("aria-hidden", "true");
          itemBtn.appendChild(img);
        } else {
          itemBtn.appendChild(createIcon("icon-right-sidebar-open-file"));
        }
      }

      const label = document.createElement("span");
      label.className = "second-topbar-crumb-label";
      label.textContent = crumb.label;
      itemBtn.appendChild(label);

      itemBtn.addEventListener("click", () => {
        if (!crumb.isFile) {
          rightSidebarState.setExplorerSidebarOpen(true);
          if (crumb.path) {
            rightSidebarState.expandDir(crumb.path);
          }
        }
      });

      nav.appendChild(itemBtn);
    });

    left.appendChild(nav);
  } else {
    const title = document.createElement("span");
    title.className = "second-topbar-title";
    title.textContent = tab.title;
    left.appendChild(title);
  }

  container.appendChild(left);

  const right = document.createElement("div");
  right.className = "second-topbar-actions";

  if (tab.kind === "explorer") {
    const moreBtn = document.createElement("button");
    moreBtn.id = "btn-second-topbar-more";
    moreBtn.type = "button";
    moreBtn.className = "right-sidebar-topbar-btn";
    moreBtn.title = "Editor options";
    moreBtn.setAttribute("aria-label", "Editor options");
    moreBtn.setAttribute("aria-haspopup", "menu");
    moreBtn.setAttribute("aria-expanded", "false");
    moreBtn.appendChild(createIcon("icon-right-sidebar-ellipsis-vertical"));
    moreBtn.addEventListener("click", (event) => {
      event.stopPropagation();
      openSecondTopbarMenu(moreBtn, tab, model);
    });
    right.appendChild(moreBtn);

    const toggleExplorerBtn = document.createElement("button");
    toggleExplorerBtn.id = "btn-second-topbar-toggle-explorer";
    toggleExplorerBtn.type = "button";
    toggleExplorerBtn.className = `right-sidebar-topbar-btn ${
      model.explorerSidebarOpen ? "active" : ""
    }`;
    toggleExplorerBtn.title = model.explorerSidebarOpen ? "Hide Explorer" : "Show Explorer";
    toggleExplorerBtn.setAttribute("aria-label", toggleExplorerBtn.title);
    toggleExplorerBtn.setAttribute("aria-pressed", String(model.explorerSidebarOpen));
    toggleExplorerBtn.appendChild(createIcon("icon-right-sidebar-panel-left"));
    toggleExplorerBtn.addEventListener("click", () => {
      rightSidebarState.toggleExplorerSidebar();
    });
    right.appendChild(toggleExplorerBtn);

    const refreshBtn = document.createElement("button");
    refreshBtn.id = "btn-second-topbar-refresh";
    refreshBtn.type = "button";
    refreshBtn.className = "right-sidebar-topbar-btn";
    refreshBtn.title = "Refresh workspace tree";
    refreshBtn.setAttribute("aria-label", "Refresh workspace tree");
    refreshBtn.appendChild(createIcon("icon-right-sidebar-refresh"));
    refreshBtn.addEventListener("click", () => {
      onRefreshExplorer();
    });
    right.appendChild(refreshBtn);
  } else {
    const closeTabBtn = document.createElement("button");
    closeTabBtn.type = "button";
    closeTabBtn.className = "right-sidebar-topbar-btn";
    closeTabBtn.title = `Close ${tab.title}`;
    closeTabBtn.setAttribute("aria-label", `Close ${tab.title}`);
    closeTabBtn.appendChild(createIcon("icon-right-sidebar-close"));
    closeTabBtn.addEventListener("click", () => {
      rightSidebarState.closeTab(tab.id);
    });
    right.appendChild(closeTabBtn);
  }

  container.appendChild(right);
}
