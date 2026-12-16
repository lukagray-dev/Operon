/**
 * Right Sidebar First Topbar (Tabbar Management)
 * (`apps/ui/src/ts/right-sidebar/topbar/topbar.ts`).
 *
 * Displays opened Right Sidebar tabs (files, Review, Side Question, Terminal, Browser)
 * alongside the `+` button (which reveals the Empty State without closing open tabs)
 * and overlay close button on compact/mobile/IDE surfaces.
 */

import { appState } from "../../shared/state.js";
import { hasUnsavedExplorerFile } from "../main-content/explorer/exp-editor/expEditor.js";
import { rightSidebarState } from "../state.js";
import type { RightSidebarDisplayModel, RightSidebarTab } from "../types.js";

function createIcon(iconClass: string): HTMLSpanElement {
  const icon = document.createElement("span");
  icon.className = `ui-icon ${iconClass}`;
  icon.setAttribute("aria-hidden", "true");
  return icon;
}

function createTabElement(tab: RightSidebarTab, isActive: boolean): HTMLDivElement {
  const tabEl = document.createElement("div");
  tabEl.className = `right-sidebar-tab ${isActive ? "is-active" : ""}`;
  const dirty =
    tab.kind === "explorer" &&
    tab.filePath &&
    hasUnsavedExplorerFile(tab.filePath, tab.workspaceDir ?? null);
  tabEl.classList.toggle("is-dirty", Boolean(dirty));
  tabEl.setAttribute("role", "tab");
  tabEl.setAttribute("aria-selected", String(isActive));
  tabEl.title = (tab.filePath || tab.title) + (dirty ? " · Unsaved changes" : "");

  const mainBtn = document.createElement("button");
  mainBtn.type = "button";
  mainBtn.className = "right-sidebar-tab-btn";

  if (tab.fileIconSrc) {
    const img = document.createElement("img");
    img.className = "right-sidebar-tab-file-icon";
    img.src = tab.fileIconSrc;
    img.alt = "";
    img.setAttribute("aria-hidden", "true");
    mainBtn.appendChild(img);
  } else {
    mainBtn.appendChild(createIcon(tab.iconClass));
  }

  const label = document.createElement("span");
  label.className = "right-sidebar-tab-label";
  label.textContent = tab.title;
  mainBtn.appendChild(label);

  mainBtn.addEventListener("click", () => {
    rightSidebarState.selectTab(tab.id);
  });

  tabEl.appendChild(mainBtn);

  if (tab.closable) {
    const closeBtn = document.createElement("button");
    closeBtn.type = "button";
    closeBtn.className = "right-sidebar-tab-close";
    closeBtn.setAttribute("aria-label", `Close ${tab.title}${dirty ? " (unsaved changes)" : ""}`);
    closeBtn.appendChild(createIcon("icon-right-sidebar-close"));
    closeBtn.addEventListener("click", (event) => {
      event.stopPropagation();
      rightSidebarState.closeTab(tab.id);
    });
    tabEl.appendChild(closeBtn);
  }

  return tabEl;
}

/**
 * Renders the Right Sidebar First Topbar (Tabbar) inside `#right-sidebar-topbar`.
 * Hidden automatically when 0 tabs exist and running in docked mode, matching Screenshot 4,
 * while remaining visible whenever >= 1 tab is open (including when `+` shows Empty State).
 */
export function renderRightSidebarTopbar(
  container: HTMLElement,
  model: RightSidebarDisplayModel,
): void {
  const hasTabs = model.tabs.length > 0;
  const showOverlayClose = model.layoutMode === "overlay";

  if (!hasTabs && !showOverlayClose) {
    container.hidden = true;
    container.replaceChildren();
    return;
  }

  container.hidden = false;
  container.replaceChildren();

  const tabsScroll = document.createElement("div");
  tabsScroll.className = "right-sidebar-tabs-scroll";
  tabsScroll.setAttribute("role", "tablist");
  tabsScroll.setAttribute("aria-label", "Right sidebar tabs");

  for (const tab of model.tabs) {
    const isActive = tab.id === model.activeTabId;
    tabsScroll.appendChild(createTabElement(tab, isActive));
  }

  if (hasTabs) {
    const addBtn = document.createElement("button");
    addBtn.id = "btn-right-sidebar-new-tab";
    addBtn.type = "button";
    addBtn.className = `right-sidebar-tab-add ${model.isEmptyState ? "is-active" : ""}`;
    addBtn.title = "Open new tab (Empty State)";
    addBtn.setAttribute("aria-label", "Open new tab");
    addBtn.appendChild(createIcon("icon-right-sidebar-plus"));
    addBtn.addEventListener("click", () => {
      rightSidebarState.showEmptyState();
    });
    tabsScroll.appendChild(addBtn);
  }

  container.appendChild(tabsScroll);

  if (showOverlayClose) {
    const actions = document.createElement("div");
    actions.className = "right-sidebar-topbar-actions";

    const closeOverlayBtn = document.createElement("button");
    closeOverlayBtn.id = "btn-right-sidebar-close";
    closeOverlayBtn.type = "button";
    closeOverlayBtn.className = "right-sidebar-topbar-btn right-sidebar-overlay-close";
    closeOverlayBtn.setAttribute("aria-label", "Close Right Sidebar");
    closeOverlayBtn.title = "Close Right Sidebar";
    closeOverlayBtn.appendChild(createIcon("icon-right-sidebar-close"));
    closeOverlayBtn.addEventListener("click", () => {
      appState.setRightSidebarOpen(false);
    });
    actions.appendChild(closeOverlayBtn);
    container.appendChild(actions);
  }
}
