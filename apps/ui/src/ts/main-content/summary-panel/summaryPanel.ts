/**
 * Cross-Surface Session Summary / Overview Panel Controller
 * (`apps/ui/src/ts/main-content/summary-panel/summaryPanel.ts`).
 *
 * Surface behavior:
 * - Desktop (`data-host="desktop"`) + Work mode: opens on the right side of
 *   `#main-workspace-stage`, pushing conversation & input left when docked
 *   (`stageWidth >= 780px`) and floating over the right edge when narrow.
 * - Mobile (`data-host="mobile"`) + Work mode + connected Remote Cockpit:
 *   slides up from the bottom of the screen up to 50% viewport height.
 * - VS Code & Chrome, plus Research mode everywhere: completely disabled.
 *
 * Strictly uses `document.createElement` + `textContent` (zero `innerHTML`
 * interpolation) and derives Artifacts & Media purely from `messagesState`.
 */

import { openSavedSideChat } from "../../right-sidebar/main-content/side-question/actions.js";
import {
  getSideChats,
  onSideChatArchiveChange,
} from "../../right-sidebar/main-content/side-question/archive.js";
import { sidebarState } from "../../left-sidebar/state.js";
import { mapTargetToTabKind, rightSidebarState } from "../../right-sidebar/state.js";
import { appState } from "../../shared/state.js";
import type { HostKind } from "../../shared/types.js";
import { resolveDevToolFileIcon } from "../messages/asistant/work-group/tool-file-meta.js";
import { messagesState } from "../messages/shared/state.js";
import { buildSummaryPanelDisplayModel, formatMediaSizeLabel } from "./state.js";
import type {
  SummaryArtifactItem,
  SummaryMediaItem,
  SummaryNavActionId,
  SummaryPanelDisplayModel,
  SummarySubView,
} from "./types.js";

let currentSubView: SummarySubView = { kind: "overview" };
let overflowMenuEl: HTMLElement | null = null;
let lastRenderedSessionId: string | null = null;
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

function isRightSidebarMounted(): boolean {
  const el = document.getElementById("right-sidebar");
  return el?.dataset.viewsReady === "true";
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

function handleNavActionClick(actionId: SummaryNavActionId): void {
  const desktop = appState.getHostKind() === "desktop";
  if (desktop || (actionId === "side-chat" && isRightSidebarMounted())) {
    rightSidebarState.openTab({ kind: mapTargetToTabKind(actionId) });
    appState.openSummaryTarget(actionId);
    return;
  }
  if (actionId === "terminal") {
    currentSubView = { kind: "action", target: actionId };
    renderSummaryPanel();
    return;
  }
  appState.openSummaryTarget(actionId);
  // If Right Sidebar is not yet mounted, open a lightweight inline preview inside Summary Panel.
  if (!isRightSidebarMounted()) {
    currentSubView = { kind: "action", target: actionId };
    renderSummaryPanel();
  }
}

function renderOverviewContent(body: HTMLElement, model: SummaryPanelDisplayModel): void {
  // 1. Primary 4 navigation rows (`Review`, `Files`, `Terminal`, `Side Chat`)
  const navList = document.createElement("div");
  navList.className = "summary-nav-list";
  navList.setAttribute("role", "navigation");
  navList.setAttribute("aria-label", "Session tools");

  for (const action of model.navActions) {
    const row = document.createElement("button");
    row.type = "button";
    row.className = "summary-row-btn summary-nav-row";
    row.dataset.summaryAction = action.id;
    if (action.isActive) {
      row.classList.add("is-active");
    }

    const left = document.createElement("span");
    left.className = "summary-row-left";
    left.appendChild(createIconSpan(action.iconClass));

    const label = document.createElement("span");
    label.className = "summary-row-label";
    label.textContent = action.label;
    left.appendChild(label);

    row.appendChild(left);

    if (action.count > 0) {
      const badge = document.createElement("span");
      badge.className = "summary-count-badge";
      badge.textContent = String(action.count);
      row.appendChild(badge);
    }

    row.addEventListener("click", () => {
      handleNavActionClick(action.id);
    });
    navList.appendChild(row);
  }
  body.appendChild(navList);

  // 2. Artifacts section
  const artifactsSection = createSectionContainer("Artifacts", model.artifacts.length);
  if (model.artifacts.length === 0) {
    const empty = document.createElement("div");
    empty.className = "summary-section-empty";
    empty.textContent = "No artifacts generated in this session yet.";
    artifactsSection.appendChild(empty);
  } else {
    for (const artifact of model.artifacts) {
      artifactsSection.appendChild(createArtifactRow(artifact));
    }
  }
  body.appendChild(artifactsSection);

  const chats = getSideChats().filter((chat) => chat.session_id === model.activeSession?.id);
  const sideChats = createSectionContainer("Side Chats", chats.length);
  for (const chat of chats) {
    const row = document.createElement("button");
    row.type = "button";
    row.className = "summary-row-btn summary-item-row";
    row.dataset.sideChatId = chat.thread_id;
    row.title = chat.title;
    const left = document.createElement("span");
    left.className = "summary-row-left";
    const label = document.createElement("span");
    label.className = "summary-row-label";
    label.textContent = chat.title;
    left.append(createIconSpan("icon-summary-side-chat"), label);
    row.append(left);
    row.onclick = () => void openSavedSideChat(chat);
    sideChats.append(row);
  }
  if (!chats.length) {
    const empty = document.createElement("div");
    empty.className = "summary-section-empty";
    empty.textContent = "No Side Chats in this session.";
    sideChats.append(empty);
  }
  body.append(sideChats);

  // 3. Media section
  const mediaSection = createSectionContainer("Media", model.media.length);
  if (model.media.length === 0) {
    const empty = document.createElement("div");
    empty.className = "summary-section-empty";
    empty.textContent = "No media uploaded or inspected yet.";
    mediaSection.appendChild(empty);
  } else {
    for (const media of model.media) {
      mediaSection.appendChild(createMediaRow(media));
    }
  }
  body.appendChild(mediaSection);
}

function createSectionContainer(title: string, count: number): HTMLElement {
  const section = document.createElement("section");
  section.className = "summary-section";

  const header = document.createElement("div");
  header.className = "summary-section-header";

  const titleEl = document.createElement("span");
  titleEl.className = "summary-section-title";
  titleEl.textContent = title;

  const badge = document.createElement("span");
  badge.className = "summary-count-badge";
  badge.textContent = String(count);

  header.appendChild(titleEl);
  header.appendChild(badge);
  section.appendChild(header);

  return section;
}

function createArtifactRow(artifact: SummaryArtifactItem): HTMLButtonElement {
  const row = document.createElement("button");
  row.type = "button";
  row.className = "summary-row-btn summary-item-row";
  row.title = artifact.path;

  const left = document.createElement("span");
  left.className = "summary-row-left";
  const iconClass =
    artifact.kind === "walkthrough" ? "icon-summary-walkthrough" : "icon-summary-plan";
  left.appendChild(createIconSpan(iconClass));

  const label = document.createElement("span");
  label.className = "summary-row-label";
  label.textContent = artifact.title;
  left.appendChild(label);

  row.appendChild(left);
  row.addEventListener("click", () => {
    currentSubView = { kind: "artifact", artifactId: artifact.id };
    renderSummaryPanel();
  });
  return row;
}

function createMediaRow(media: SummaryMediaItem): HTMLButtonElement {
  const row = document.createElement("button");
  row.type = "button";
  row.className = "summary-row-btn summary-item-row";
  row.title = media.filename;

  const left = document.createElement("span");
  left.className = "summary-row-left";
  left.appendChild(createIconSpan("icon-summary-media"));

  const label = document.createElement("span");
  label.className = "summary-row-label";
  label.textContent = media.filename;
  left.appendChild(label);

  row.appendChild(left);

  const sizeLabel = formatMediaSizeLabel(media.sizeBytes);
  if (sizeLabel) {
    const meta = document.createElement("span");
    meta.className = "summary-item-meta";
    meta.textContent = sizeLabel;
    row.appendChild(meta);
  }

  row.addEventListener("click", () => {
    currentSubView = { kind: "media", mediaId: media.mediaId };
    renderSummaryPanel();
  });
  return row;
}

function renderInlineSubView(
  body: HTMLElement,
  model: SummaryPanelDisplayModel,
  subView: Exclude<SummarySubView, { kind: "overview" }>,
): void {
  const backBar = document.createElement("button");
  backBar.type = "button";
  backBar.className = "summary-back-btn";
  backBar.appendChild(createIconSpan("icon-summary-back"));
  const backLabel = document.createElement("span");
  backLabel.textContent = "Back to Overview";
  backBar.appendChild(backLabel);
  backBar.addEventListener("click", () => {
    currentSubView = { kind: "overview" };
    renderSummaryPanel();
  });
  body.appendChild(backBar);

  const content = document.createElement("div");
  content.className = "summary-subview-content";

  if (subView.kind === "artifact") {
    const artifact = model.artifacts.find((a) => a.id === subView.artifactId);
    if (!artifact) {
      currentSubView = { kind: "overview" };
      renderOverviewContent(body, model);
      return;
    }
    const title = document.createElement("div");
    title.className = "summary-subview-title";
    title.textContent = artifact.title;
    const pathEl = document.createElement("div");
    pathEl.className = "summary-subview-path";
    pathEl.textContent = artifact.path;
    const pre = document.createElement("pre");
    pre.className = "summary-subview-pre";
    pre.textContent = artifact.previewContent.trim() || "Artifact content is stored in workspace.";
    content.append(title, pathEl, pre);
    body.appendChild(content);
    return;
  }

  if (subView.kind === "media") {
    const media = model.media.find((m) => m.mediaId === subView.mediaId);
    if (!media) {
      currentSubView = { kind: "overview" };
      renderOverviewContent(body, model);
      return;
    }
    const title = document.createElement("div");
    title.className = "summary-subview-title";
    title.textContent = media.filename;
    const meta = document.createElement("div");
    meta.className = "summary-subview-note";
    const sizeText = formatMediaSizeLabel(media.sizeBytes);
    meta.textContent = [media.mimeType, sizeText].filter(Boolean).join(" · ");
    const idLine = document.createElement("div");
    idLine.className = "summary-subview-path";
    idLine.textContent = media.mediaId;
    content.append(title, meta, idLine);
    body.appendChild(content);
    return;
  }

  // `subView.kind === "action"` (pre-right-sidebar inline preview)
  if (subView.target === "review") {
    const heading = document.createElement("div");
    heading.className = "summary-subview-title";
    heading.textContent = "Review";
    content.appendChild(heading);

    if (model.modifiedFiles.length === 0) {
      const empty = document.createElement("div");
      empty.className = "summary-subview-note";
      empty.textContent = "No modified files in this session yet.";
      content.appendChild(empty);
    } else {
      for (const file of model.modifiedFiles) {
        const row = document.createElement("div");
        row.className = "summary-preview-row";
        row.title = file.path;
        const iconSrc = resolveDevToolFileIcon(file.path);
        if (iconSrc) {
          const img = document.createElement("img");
          img.className = "summary-dev-file-icon";
          img.src = iconSrc;
          img.alt = "";
          img.setAttribute("aria-hidden", "true");
          row.appendChild(img);
        } else {
          row.appendChild(createIconSpan("icon-summary-files"));
        }
        const name = document.createElement("span");
        name.className = "summary-row-label";
        name.textContent = file.fileName;
        row.appendChild(name);

        if (file.insertions > 0 || file.deletions > 0) {
          const stats = document.createElement("span");
          stats.className = "summary-diff-stats";
          const add = document.createElement("span");
          add.className = "stat-add-text";
          add.textContent = `+${file.insertions}`;
          const del = document.createElement("span");
          del.className = "stat-del-text";
          del.textContent = `-${file.deletions}`;
          stats.append(add, del);
          row.appendChild(stats);
        }
        content.appendChild(row);
      }
    }

    const hint = document.createElement("div");
    hint.className = "summary-subview-hint";
    hint.textContent = "Full diff review will open in the Right Sidebar once built.";
    content.appendChild(hint);
    body.appendChild(content);
    return;
  }

  if (subView.target === "files") {
    const heading = document.createElement("div");
    heading.className = "summary-subview-title";
    heading.textContent = "Files";
    content.appendChild(heading);

    if (model.touchedFiles.length === 0) {
      const empty = document.createElement("div");
      empty.className = "summary-subview-note";
      empty.textContent = "No files inspected or modified in this session yet.";
      content.appendChild(empty);
    } else {
      for (const file of model.touchedFiles) {
        const row = document.createElement("div");
        row.className = "summary-preview-row";
        row.title = file.path;
        const iconSrc = resolveDevToolFileIcon(file.path);
        if (iconSrc) {
          const img = document.createElement("img");
          img.className = "summary-dev-file-icon";
          img.src = iconSrc;
          img.alt = "";
          img.setAttribute("aria-hidden", "true");
          row.appendChild(img);
        } else {
          row.appendChild(createIconSpan("icon-summary-files"));
        }
        const name = document.createElement("span");
        name.className = "summary-row-label";
        name.textContent = file.fileName;
        const tag = document.createElement("span");
        tag.className = "summary-item-meta";
        tag.textContent = file.action;
        row.append(name, tag);
        content.appendChild(row);
      }
    }

    const hint = document.createElement("div");
    hint.className = "summary-subview-hint";
    hint.textContent = "Workspace explorer will open in the Right Sidebar once built.";
    content.appendChild(hint);
    body.appendChild(content);
    return;
  }

  if (subView.target === "terminal") {
    const heading = document.createElement("div");
    heading.className = "summary-subview-title";
    heading.textContent = "Terminal";
    content.appendChild(heading);

    if (model.commands.length === 0) {
      const empty = document.createElement("div");
      empty.className = "summary-subview-note";
      empty.textContent = "No commands executed in this session yet.";
      content.appendChild(empty);
    } else {
      for (const cmd of model.commands) {
        const card = document.createElement("div");
        card.className = "summary-cmd-card";
        const cmdLine = document.createElement("div");
        cmdLine.className = "summary-cmd-line";
        cmdLine.textContent = `$ ${cmd.command}`;
        const status = document.createElement("span");
        status.className = `summary-cmd-status is-${cmd.status}`;
        status.textContent = cmd.status;
        card.append(cmdLine, status);
        content.appendChild(card);
      }
    }

    const hint = document.createElement("div");
    hint.className = "summary-subview-hint";
    hint.textContent = "Interactive terminals are available in Operon Desktop.";
    content.appendChild(hint);
    body.appendChild(content);
    return;
  }

  // `subView.target === "side-chat"`
  const heading = document.createElement("div");
  heading.className = "summary-subview-title";
  heading.textContent = "Side Chat";
  const note = document.createElement("div");
  note.className = "summary-subview-note";
  note.textContent = model.activeSession?.workspace_dir
    ? `Context: ${model.activeSession.workspace_dir}`
    : "Standalone Work session context";
  const hint = document.createElement("div");
  hint.className = "summary-subview-hint";
  hint.textContent = "Side Chat panel will connect when Right Sidebar & backend wiring are added.";
  content.append(heading, note, hint);
  body.appendChild(content);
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
  if (snapshot.activeSessionId !== lastRenderedSessionId) {
    lastRenderedSessionId = snapshot.activeSessionId;
    currentSubView = { kind: "overview" };
  }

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
  if (currentSubView.kind === "overview") {
    renderOverviewContent(body, model);
  } else {
    renderInlineSubView(body, model, currentSubView);
  }
  panel.appendChild(body);
}

/**
 * Initializes the Session Summary / Overview Panel on Desktop and Mobile.
 * Returns immediately with zero DOM hooks on VS Code and Chrome.
 */
export function initSummaryPanel(host: HostKind): void {
  onSideChatArchiveChange(renderSummaryPanel);
  if (host !== "desktop" && host !== "mobile") {
    return;
  }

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

  messagesState.onFullReset(() => {
    currentSubView = { kind: "overview" };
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
