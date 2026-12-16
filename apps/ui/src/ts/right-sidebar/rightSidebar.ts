/**
 * Cross-Surface Right Sidebar Controller
 * (`apps/ui/src/ts/right-sidebar/rightSidebar.ts`).
 *
 * Coordinates `#right-sidebar` visibility, Desktop left-edge resizing,
 * compact/overlay drawer behavior across surfaces, and renders:
 * - First Topbar (`topbar/`): Tabbar + `+` empty-state trigger
 * - Shared Second Topbar (`second-topbar/`): Breadcrumbs, Explorer toggle, Refresh, options
 * - Main Content (`main-content/`): Empty State or dedicated Explorer + Editor (and future tabs)
 */

import { renderBrowser, suspendBrowser } from "./main-content/browser/browser.js";
import { messagesState } from "../main-content/messages/shared/state.js";
import { appState } from "../shared/state.js";
import type { HostKind } from "../shared/types.js";
import {
  dismissRightSidebarEmptyMenu,
  renderRightSidebarEmptyState,
} from "./main-content/emptyState.js";
import {
  refreshExplorerWorkspace,
  renderExplorerWorkspace,
  setExplorerCacheUpdateListener,
} from "./main-content/explorer/explorer.js";
import { renderArtifactsView } from "./main-content/artifacts/artifacts.js";
import { renderMediaView } from "./main-content/media/media.js";
import { revealDirectory } from "./main-content/explorer/exp-sidebar/expSidebar.js";
import {
  clearReadTarget,
  invalidateEditor,
  onExplorerDraftChange,
} from "./main-content/explorer/exp-editor/expEditor.js";
import { renderReviewView } from "./main-content/review/review.js";
import { reviewState } from "./main-content/review/state.js";
import { initSideChats } from "./main-content/side-question/actions.js";
import { onSideChatArchiveChange } from "./main-content/side-question/archive.js";
import { suspendSideChatWorkGroup } from "./main-content/side-question/reply.js";
import {
  dismissSideQuestionPopovers,
  renderSideQuestionView,
} from "./main-content/side-question/sideQuestion.js";
import { sideQuestionState } from "./main-content/side-question/state.js";
import { terminalState } from "./main-content/terminal/state.js";
import {
  initTerminalNotifications,
  pruneClosedTerminalMounts,
} from "./main-content/terminal/main-content/terminalMain.js";
import { renderTerminalView } from "./main-content/terminal/terminal.js";
import {
  dismissSecondTopbarMenu,
  renderRightSidebarSecondTopbar,
} from "./second-topbar/secondTopbar.js";
import {
  buildRightSidebarDisplayModel,
  RIGHT_SIDEBAR_COMPACT_BREAKPOINT_PX,
  RIGHT_SIDEBAR_MIN_WIDTH_PX,
  rightSidebarState,
} from "./state.js";
import { renderRightSidebarTopbar } from "./topbar/topbar.js";
import type { RightSidebarTab } from "./types.js";

function getViewportWidth(): number {
  return typeof window !== "undefined" ? window.innerWidth : 1280;
}

function isCompactDesktop(): boolean {
  return (
    appState.getHostKind() === "desktop" &&
    getViewportWidth() <= RIGHT_SIDEBAR_COMPACT_BREAKPOINT_PX
  );
}

function renderPendingTabPlaceholder(container: HTMLElement, tab: RightSidebarTab): void {
  container.replaceChildren();
  const wrap = document.createElement("div");
  wrap.className = "right-sidebar-tab-placeholder";

  const icon = document.createElement("span");
  icon.className = `ui-icon ${tab.iconClass}`;
  icon.setAttribute("aria-hidden", "true");

  const title = document.createElement("div");
  title.className = "right-sidebar-placeholder-title";
  title.textContent = tab.title;

  const desc = document.createElement("div");
  desc.className = "right-sidebar-placeholder-desc";
  desc.textContent =
    tab.kind === "side-chat"
      ? "Ask a side question without interrupting the main conversation."
      : `${tab.title} view will be implemented in the next step.`;

  wrap.append(icon, title, desc);
  container.appendChild(wrap);
}

// Refresh once on entry. While a panel is visible it may render many times
// per second as the assistant streams and RPC results update local state.
let visibleTabId: string | null = null;

/** Synchronizes `#right-sidebar`, backdrop, Tabbar, Second Topbar, and main content. */
export function renderRightSidebar(): void {
  const sidebar = document.getElementById("right-sidebar");
  const backdrop = document.getElementById("right-sidebar-backdrop");
  const topbarEl = document.getElementById("right-sidebar-topbar");
  const secondTopbarEl = document.getElementById("right-sidebar-second-topbar");
  const mainEl = document.getElementById("right-sidebar-main");
  if (!sidebar || !topbarEl || !secondTopbarEl || !mainEl) {
    return;
  }

  const model = buildRightSidebarDisplayModel(
    appState.getSnapshot(),
    messagesState.getItems(),
    getViewportWidth(),
  );
  if (!model.isOpen || model.activeTab?.kind !== "browser") suspendBrowser();
  if (!model.isOpen || model.activeTab?.kind !== "side-chat") suspendSideChatWorkGroup();

  if (!model.isOpen) {
    visibleTabId = null;
    dismissRightSidebarEmptyMenu();
    dismissSecondTopbarMenu();
    dismissSideQuestionPopovers();
    sidebar.hidden = true;
    sidebar.removeAttribute("data-layout");
    if (backdrop) {
      backdrop.hidden = true;
    }
    return;
  }

  const enteringTab = visibleTabId !== model.activeTabId;
  visibleTabId = model.activeTabId;
  if (enteringTab && model.hostKind === "desktop") {
    if (model.activeTab?.kind === "review") reviewState.refresh();
    if (model.activeTab?.kind === "explorer") invalidateEditor();
  }
  sidebar.hidden = false;
  sidebar.dataset.layout = model.layoutMode;

  if (backdrop) {
    backdrop.hidden = model.layoutMode !== "overlay";
  }

  renderRightSidebarTopbar(topbarEl, model);
  renderRightSidebarSecondTopbar(
    secondTopbarEl,
    model,
    () => {
      refreshExplorerWorkspace(true);
    },
    revealDirectory,
  );

  if (model.isEmptyState || !model.activeTab) {
    dismissSecondTopbarMenu();
    dismissSideQuestionPopovers();
    mainEl.classList.remove("is-tab-active");
    renderRightSidebarEmptyState(mainEl, model);
    return;
  }

  dismissRightSidebarEmptyMenu();
  mainEl.classList.add("is-tab-active");

  if (model.activeTab.kind === "explorer") {
    dismissSideQuestionPopovers();
    renderExplorerWorkspace(mainEl, model);
    return;
  }

  if (model.activeTab.kind === "terminal") {
    dismissSideQuestionPopovers();
    renderTerminalView(mainEl);
    return;
  }

  if (model.activeTab.kind === "side-chat") {
    renderSideQuestionView(mainEl, model.activeTab.id);
    return;
  }

  if (model.activeTab.kind === "media") {
    dismissSideQuestionPopovers();
    renderMediaView(mainEl, appState.getActiveSessionId(), enteringTab);
    return;
  }

  if (model.activeTab.kind === "artifacts") {
    dismissSideQuestionPopovers();
    renderArtifactsView(mainEl, model.activeTab);
    return;
  }

  if (model.activeTab.kind === "review") {
    dismissSideQuestionPopovers();
    renderReviewView(mainEl);
    return;
  }

  dismissSideQuestionPopovers();
  if (model.activeTab.kind === "browser") {
    renderBrowser(mainEl, model.activeTab.id);
    return;
  }

  renderPendingTabPlaceholder(mainEl, model.activeTab);
}

function setupDesktopResizeHandle(host: HostKind): void {
  if (host !== "desktop") {
    return;
  }

  const handle = document.getElementById("right-sidebar-resize-handle");
  const sidebar = document.getElementById("right-sidebar");
  const viewport = document.getElementById("main-viewport");
  if (!handle || !sidebar) {
    return;
  }

  let isResizing = false;
  let startX = 0;
  let startWidth = 520;

  handle.addEventListener("mousedown", (event: MouseEvent) => {
    if (isCompactDesktop()) {
      return;
    }
    event.preventDefault();
    isResizing = true;
    startX = event.clientX;
    startWidth = sidebar.getBoundingClientRect().width || 520;
    handle.classList.add("resizing");
    document.body.style.cursor = "ew-resize";
  });

  window.addEventListener("mousemove", (event: MouseEvent) => {
    if (!isResizing) {
      return;
    }
    const viewportWidth = viewport?.getBoundingClientRect().width || window.innerWidth;
    const maxAllowed = Math.max(RIGHT_SIDEBAR_MIN_WIDTH_PX, Math.floor(viewportWidth * 0.72));
    const delta = startX - event.clientX;
    const clamped = Math.max(RIGHT_SIDEBAR_MIN_WIDTH_PX, Math.min(maxAllowed, startWidth + delta));
    sidebar.style.width = `${clamped}px`;
    sidebar.style.minWidth = `${clamped}px`;
  });

  window.addEventListener("mouseup", () => {
    if (!isResizing) {
      return;
    }
    isResizing = false;
    handle.classList.remove("resizing");
    document.body.style.cursor = "";
  });
}

/** Initializes the cross-surface Right Sidebar (`apps/ui/src/ts/right-sidebar/`). */
export function initRightSidebar(host: HostKind): void {
  setupDesktopResizeHandle(host);
  if (host === "desktop") initTerminalNotifications();
  initSideChats();

  setExplorerCacheUpdateListener(() => {
    if (appState.getRightSidebarOpen()) {
      renderRightSidebar();
    }
  });

  const backdrop = document.getElementById("right-sidebar-backdrop");
  backdrop?.addEventListener("click", () => {
    dismissRightSidebarEmptyMenu();
    dismissSecondTopbarMenu();
    dismissSideQuestionPopovers();
    appState.setRightSidebarOpen(false);
  });

  window.addEventListener("click", () => {
    dismissRightSidebarEmptyMenu();
    dismissSecondTopbarMenu();
    dismissSideQuestionPopovers();
  });

  window.addEventListener("resize", () => {
    dismissRightSidebarEmptyMenu();
    dismissSecondTopbarMenu();
    dismissSideQuestionPopovers();
    if (appState.getRightSidebarOpen()) {
      renderRightSidebar();
    }
  });

  window.addEventListener("keydown", (event: KeyboardEvent) => {
    if (event.key !== "Escape") {
      return;
    }
    if (event.target instanceof HTMLElement && event.target.closest(".terminal-main-pane")) return;
    dismissRightSidebarEmptyMenu();
    dismissSecondTopbarMenu();
    dismissSideQuestionPopovers();
    const snapshot = appState.getSnapshot();
    if (snapshot.rightSidebarOpen && (host !== "desktop" || isCompactDesktop())) {
      appState.setRightSidebarOpen(false);
    }
  });

  const workspaceIdentity = () =>
    JSON.stringify([
      appState.getActiveMode(),
      appState.getActiveSessionId(),
      appState.getActiveWorkspaceDir(),
    ]);
  let workspace = workspaceIdentity();
  appState.subscribe(() => {
    const nextWorkspace = workspaceIdentity();
    if (nextWorkspace !== workspace) {
      workspace = nextWorkspace;
      clearReadTarget();
      rightSidebarState.reset();
      terminalState.reset();
      reviewState.reset();
    }
    renderRightSidebar();
  });

  rightSidebarState.subscribe(() => {
    if (!rightSidebarState.getTabs().some((tab) => tab.kind === "terminal")) terminalState.reset();
    if (appState.getRightSidebarOpen()) {
      renderRightSidebar();
    }
  });

  onExplorerDraftChange(() => {
    if (appState.getRightSidebarOpen()) renderRightSidebar();
  });

  terminalState.subscribe(() => {
    pruneClosedTerminalMounts(new Set(terminalState.getTerminals().map((term) => term.id)));
    const activeTab = rightSidebarState.getActiveTab();
    const activeTerm = terminalState.getActiveTerminal();
    if (activeTab && activeTab.kind === "terminal" && activeTerm) {
      rightSidebarState.updateTabTitle(activeTab.id, activeTerm.title);
    }
    if (appState.getRightSidebarOpen()) {
      renderRightSidebar();
    }
  });

  sideQuestionState.subscribe(() => {
    if (appState.getRightSidebarOpen() && rightSidebarState.getActiveTab()?.kind === "side-chat") {
      renderRightSidebar();
    }
  });
  onSideChatArchiveChange(() => {
    if (appState.getRightSidebarOpen() && !rightSidebarState.getActiveTab()) renderRightSidebar();
  });

  reviewState.subscribe(() => {
    if (appState.getRightSidebarOpen()) {
      renderRightSidebar();
    }
  });

  messagesState.onFileMutation(() => {
    if (host !== "desktop") return;
    refreshExplorerWorkspace(true);
    if (appState.getRightSidebarOpen() && rightSidebarState.getActiveTab()?.kind === "review")
      reviewState.refresh(true);
  });

  // Refresh transcript-derived panels without closing side questions or PTYs
  // when the main turn finishes and reloads its saved conversation.
  messagesState.subscribe(() => {
    if (appState.getRightSidebarOpen()) {
      renderRightSidebar();
    }
  });

  renderRightSidebar();
}
