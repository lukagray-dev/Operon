/** Responsive shell for the session overview shared with the right sidebar. */
import { onSideChatArchiveChange } from "../../right-sidebar/main-content/side-question/archive.js";
import { buildSessionSections } from "../../right-sidebar/main-content/emptyState.js";
import { buildRightSidebarDisplayModel, rightSidebarState } from "../../right-sidebar/state.js";
import { sidebarState } from "../../left-sidebar/state.js";
import { appState } from "../../shared/state.js";
import { messagesState } from "../messages/shared/state.js";
import { buildSummaryPanelDisplayModel } from "./state.js";
import type { SummaryPanelDisplayModel } from "./types.js";

let overflowMenuEl: HTMLElement | null = null;
let stageWidthPx = 0;

function dismissOverflowMenu(): void {
  if (overflowMenuEl) {
    overflowMenuEl.remove();
    overflowMenuEl = null;
  }
  const moreBtn = document.getElementById("summary-panel-more-btn");
  moreBtn?.classList.remove("active");
  moreBtn?.setAttribute("aria-expanded", "false");
}

function measureStageWidth(): number {
  const stage = document.getElementById("main-workspace-stage");
  if (stage) {
    const width = stage.getBoundingClientRect().width;
    if (width > 0) {
      stageWidthPx = Math.round(width);
      return stageWidthPx;
    }
  }
  if (typeof window !== "undefined" && window.innerWidth > 0) {
    // Fallback before first layout paint: approximate stage width minus docked left sidebar if open.
    const sidebar = document.getElementById("left-sidebar");
    const sidebarWidth =
      appState.getHostKind() === "desktop" && appState.getSidebarOpen() && sidebar
        ? sidebar.getBoundingClientRect().width || 288
        : 0;
    stageWidthPx = Math.max(0, Math.round(window.innerWidth - sidebarWidth));
  }
  return stageWidthPx;
}

function createIconSpan(iconClass: string): HTMLSpanElement {
  const span = document.createElement("span");
  span.className = `ui-icon ${iconClass}`;
  span.setAttribute("aria-hidden", "true");
  return span;
}

function openOverflowMenu(anchorBtn: HTMLButtonElement, model: SummaryPanelDisplayModel): void {
  if (overflowMenuEl) {
    dismissOverflowMenu();
    return;
  }

  const menu = document.createElement("div");
  menu.className = "summary-overflow-menu";
  menu.setAttribute("role", "menu");

  if (model.canDock) {
    const isCurrentlyFloating = model.layoutMode === "floating";
    const dockBtn = document.createElement("button");
    dockBtn.type = "button";
    dockBtn.className = "summary-overflow-item";
    dockBtn.setAttribute("role", "menuitem");
    dockBtn.appendChild(
      createIconSpan(isCurrentlyFloating ? "icon-summary-dock" : "icon-summary-float"),
    );
    const label = document.createElement("span");
    label.textContent = isCurrentlyFloating ? "Dock Panel" : "Float Panel";
    dockBtn.appendChild(label);
    dockBtn.addEventListener("click", (event) => {
      event.stopPropagation();
      dismissOverflowMenu();
      appState.setSummaryPanelModeOverride(isCurrentlyFloating ? "docked" : "floating");
    });
    menu.appendChild(dockBtn);
  }

  const refreshBtn = document.createElement("button");
  refreshBtn.type = "button";
  refreshBtn.className = "summary-overflow-item";
  refreshBtn.setAttribute("role", "menuitem");
  refreshBtn.appendChild(createIconSpan("icon-summary-refresh"));
  const refreshLabel = document.createElement("span");
  refreshLabel.textContent = "Refresh";
  refreshBtn.appendChild(refreshLabel);
  refreshBtn.addEventListener("click", (event) => {
    event.stopPropagation();
    dismissOverflowMenu();
    renderSummaryPanel();
  });
  menu.appendChild(refreshBtn);

  const closeBtn = document.createElement("button");
  closeBtn.type = "button";
  closeBtn.className = "summary-overflow-item";
  closeBtn.setAttribute("role", "menuitem");
  closeBtn.appendChild(createIconSpan("icon-summary-close"));
  const closeLabel = document.createElement("span");
  closeLabel.textContent = "Close Overview";
  closeBtn.appendChild(closeLabel);
  closeBtn.addEventListener("click", (event) => {
    event.stopPropagation();
    dismissOverflowMenu();
    appState.setOverviewOpen(false);
  });
  menu.appendChild(closeBtn);

  menu.addEventListener("click", (event) => {
    event.stopPropagation();
  });

  document.body.appendChild(menu);
  overflowMenuEl = menu;
  anchorBtn.classList.add("active");
  anchorBtn.setAttribute("aria-expanded", "true");

  const anchorRect = anchorBtn.getBoundingClientRect();
  const menuRect = menu.getBoundingClientRect();
  const margin = 8;
  const left = Math.max(
    margin,
    Math.min(
      window.innerWidth - (menuRect.width || 168) - margin,
      anchorRect.right - (menuRect.width || 168),
    ),
  );
  const top = Math.max(
    margin,
    Math.min(window.innerHeight - (menuRect.height || 100) - margin, anchorRect.bottom + 6),
  );
  menu.style.left = `${Math.round(left)}px`;
  menu.style.top = `${Math.round(top)}px`;
}

/** Synchronizes `#summary-panel`, backdrop, and `#main-workspace-stage` layout classes. */
export function renderSummaryPanel(): void {
  const panel = document.getElementById("summary-panel");
  const backdrop = document.getElementById("summary-panel-backdrop");
  const stage = document.getElementById("main-workspace-stage");
  if (!panel) {
    return;
  }

  const snapshot = appState.getSnapshot();

  const width = measureStageWidth();
  const model = buildSummaryPanelDisplayModel(
    snapshot,
    sidebarState.getSessions(),
    messagesState.getItems(),
    width,
  );

  if (!model.isOpen) {
    dismissOverflowMenu();
    panel.hidden = true;
    panel.removeAttribute("data-layout");
    if (backdrop) {
      backdrop.hidden = true;
    }
    stage?.classList.remove("has-summary-docked", "has-summary-floating", "has-summary-sheet");
    panel.replaceChildren();
    return;
  }

  panel.hidden = false;
  panel.dataset.layout = model.layoutMode;

  if (stage) {
    stage.classList.toggle("has-summary-docked", model.layoutMode === "docked");
    stage.classList.toggle("has-summary-floating", model.layoutMode === "floating");
    stage.classList.toggle("has-summary-sheet", model.layoutMode === "bottom-sheet");
  }

  if (backdrop) {
    backdrop.hidden = model.layoutMode !== "floating" && model.layoutMode !== "bottom-sheet";
  }

  panel.replaceChildren();

  if (model.layoutMode === "bottom-sheet") {
    const grabber = document.createElement("div");
    grabber.className = "summary-sheet-grabber";
    grabber.setAttribute("aria-hidden", "true");
    panel.appendChild(grabber);
  }

  const header = document.createElement("div");
  header.className = "summary-panel-header";

  const title = document.createElement("h2");
  title.className = "summary-panel-title";
  title.textContent = "Overview";
  header.appendChild(title);

  const headerActions = document.createElement("div");
  headerActions.className = "summary-panel-header-actions";

  const moreBtn = document.createElement("button");
  moreBtn.id = "summary-panel-more-btn";
  moreBtn.type = "button";
  moreBtn.className = "summary-header-icon-btn";
  moreBtn.setAttribute("aria-label", "Overview options");
  moreBtn.setAttribute("aria-haspopup", "menu");
  moreBtn.setAttribute("aria-expanded", "false");
  moreBtn.appendChild(createIconSpan("icon-summary-ellipsis-vertical"));
  moreBtn.addEventListener("click", (event) => {
    event.stopPropagation();
    openOverflowMenu(moreBtn, model);
  });
  headerActions.appendChild(moreBtn);

  if (model.layoutMode === "bottom-sheet") {
    const closeBtn = document.createElement("button");
    closeBtn.type = "button";
    closeBtn.className = "summary-header-icon-btn";
    closeBtn.setAttribute("aria-label", "Close Overview");
    closeBtn.appendChild(createIconSpan("icon-summary-close"));
    closeBtn.addEventListener("click", () => {
      appState.setOverviewOpen(false);
    });
    headerActions.appendChild(closeBtn);
  }

  header.appendChild(headerActions);
  panel.appendChild(header);

  const body = document.createElement("div");
  body.className = "summary-panel-body";
  body.append(
    buildSessionSections(
      buildRightSidebarDisplayModel(
        snapshot,
        messagesState.getSessionId() === snapshot.activeSessionId ? messagesState.getItems() : [],
        width,
        "",
      ),
      "summary",
    ),
  );
  panel.appendChild(body);
}

/** Keep layout and section contents synchronized with the active conversation. */
export function initSummaryPanel(): void {
  onSideChatArchiveChange(renderSummaryPanel);
  rightSidebarState.subscribe(renderSummaryPanel);

  const stage = document.getElementById("main-workspace-stage");
  const backdrop = document.getElementById("summary-panel-backdrop");

  backdrop?.addEventListener("click", () => {
    dismissOverflowMenu();
    appState.setOverviewOpen(false);
  });

  if (stage && typeof ResizeObserver !== "undefined") {
    const observer = new ResizeObserver((entries) => {
      for (const entry of entries) {
        const nextWidth = Math.round(entry.contentRect.width);
        if (nextWidth > 0 && nextWidth !== stageWidthPx) {
          stageWidthPx = nextWidth;
          if (appState.getOverviewOpen()) {
            renderSummaryPanel();
          }
        }
      }
    });
    observer.observe(stage);
  }

  window.addEventListener("resize", () => {
    dismissOverflowMenu();
    if (appState.getOverviewOpen()) {
      measureStageWidth();
      renderSummaryPanel();
    }
  });

  window.addEventListener("click", () => {
    dismissOverflowMenu();
  });

  window.addEventListener("keydown", (event: KeyboardEvent) => {
    if (event.key !== "Escape") {
      return;
    }
    if (overflowMenuEl) {
      dismissOverflowMenu();
      return;
    }
    const snapshot = appState.getSnapshot();
    if (!snapshot.overviewOpen) {
      return;
    }
    const model = buildSummaryPanelDisplayModel(
      snapshot,
      sidebarState.getSessions(),
      messagesState.getItems(),
      measureStageWidth(),
    );
    if (model.layoutMode === "floating" || model.layoutMode === "bottom-sheet") {
      appState.setOverviewOpen(false);
    }
  });

  appState.subscribe(() => {
    renderSummaryPanel();
  });

  sidebarState.subscribe(() => {
    if (appState.getOverviewOpen()) {
      renderSummaryPanel();
    }
  });

  messagesState.subscribe(() => {
    if (appState.getOverviewOpen()) {
      renderSummaryPanel();
    }
  });

  renderSummaryPanel();
}
