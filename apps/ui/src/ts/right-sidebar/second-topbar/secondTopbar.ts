/**
 * Shared Second Topbar Controller (`apps/ui/src/ts/right-sidebar/second-topbar/secondTopbar.ts`).
 *
 * Displayed immediately below the First Topbar (`right-sidebar/topbar/`) whenever a tab
 * is active (hidden in Empty State). Adapts cleanly per tab kind:
 * - `"explorer"`: Breadcrumb path (`Workspace > crates > ... > file`) + Explorer toggle,
 *   Refresh, and `⋮` context menu (`Copy Path`, `Close Tab`, `Close Other Tabs`).
 * - `"side-chat"`, `"review"`, `"terminal"`, `"browser"`: Contextual heading/controls.
 */

import { renderBrowserToolbar } from "../main-content/browser/toolbar.js";
import { copyTextToClipboard } from "../../main-content/messages/markdown/markdown.js";
import { resolveDevToolFileIcon } from "../../main-content/messages/asistant/work-group/tool-file-meta.js";
import { messagesState } from "../../main-content/messages/shared/state.js";
import { showConfirmDialog } from "../../shared/dialog.js";
import { appState } from "../../shared/state.js";
import { resolveArtifactDocument } from "../main-content/artifacts/state.js";
import { openArtifactSource } from "../main-content/artifacts/ipc.js";
import {
  discardExplorerDraft,
  hasUnsavedExplorerFile,
} from "../main-content/explorer/exp-editor/expEditor.js";
import { reviewState } from "../main-content/review/state.js";
import type { ReviewScope } from "../main-content/review/types.js";
import { deleteSideQuestion } from "../main-content/side-question/actions.js";
import { sideQuestionState } from "../main-content/side-question/state.js";
import { terminalState } from "../main-content/terminal/state.js";
import { rightSidebarState } from "../state.js";
import type {
  RightSidebarDisplayModel,
  RightSidebarTab,
  SecondTopbarBreadcrumb,
} from "../types.js";

let secondOverflowMenuEl: HTMLElement | null = null;
let reviewPopoverEl: HTMLElement | null = null;

/** Dismisses any floating `⋮` or Review dropdown menu opened from `#right-sidebar-second-topbar`. */
export function dismissSecondTopbarMenu(): void {
  if (secondOverflowMenuEl) {
    secondOverflowMenuEl.remove();
    secondOverflowMenuEl = null;
  }
  if (reviewPopoverEl) {
    reviewPopoverEl.remove();
    reviewPopoverEl = null;
  }
  const btn = document.getElementById("btn-second-topbar-more");
  btn?.classList.remove("active");
  btn?.setAttribute("aria-expanded", "false");

  const scopeBtn = document.getElementById("btn-review-scope");
  scopeBtn?.classList.remove("active");
  scopeBtn?.setAttribute("aria-expanded", "false");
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

function openReviewScopeMenu(anchorBtn: HTMLButtonElement): void {
  if (reviewPopoverEl) {
    dismissSecondTopbarMenu();
    return;
  }

  const currentScope = reviewState.getScope();
  const options: Array<{ id: ReviewScope; title: string; desc: string }> = [
    {
      id: "uncommitted",
      title: "Uncommitted",
      desc: "Staged index changes and working tree changes",
    },
    {
      id: "agent_edits",
      title: "Agent Edits",
      desc: "Files modified by the agent in this conversation",
    },
  ];

  const menu = document.createElement("div");
  menu.className = "review-scope-popover";
  menu.setAttribute("role", "listbox");
  menu.setAttribute("aria-label", "Review scope");

  for (const opt of options) {
    const selected = opt.id === currentScope;
    const item = document.createElement("button");
    item.type = "button";
    item.className = `review-scope-option ${selected ? "is-selected" : ""}`;
    item.setAttribute("role", "option");
    item.setAttribute("aria-selected", String(selected));

    const copy = document.createElement("div");
    copy.className = "review-scope-option-copy";
    const title = document.createElement("span");
    title.className = "review-scope-option-title";
    title.textContent = opt.title;
    const desc = document.createElement("span");
    desc.className = "review-scope-option-desc";
    desc.textContent = opt.desc;
    copy.append(title, desc);
    item.appendChild(copy);

    if (selected) {
      const check = createIcon("icon-right-sidebar-check");
      check.classList.add("review-scope-check");
      item.appendChild(check);
    }

    item.addEventListener("click", (event) => {
      event.stopPropagation();
      dismissSecondTopbarMenu();
      reviewState.setScope(opt.id);
    });
    menu.appendChild(item);
  }

  menu.addEventListener("click", (event) => {
    event.stopPropagation();
  });

  document.body.appendChild(menu);
  reviewPopoverEl = menu;
  anchorBtn.classList.add("active");
  anchorBtn.setAttribute("aria-expanded", "true");

  const anchorRect = anchorBtn.getBoundingClientRect();
  const margin = 8;
  menu.style.left = `${Math.max(margin, Math.round(anchorRect.left))}px`;
  menu.style.top = `${Math.round(anchorRect.bottom + 6)}px`;
}

function openCommitCaretMenu(anchorBtn: HTMLButtonElement): void {
  if (reviewPopoverEl) {
    dismissSecondTopbarMenu();
    return;
  }

  const menu = document.createElement("div");
  menu.className = "right-sidebar-more-menu";
  menu.setAttribute("role", "menu");

  const actions = [
    { label: "Stage All & Commit", includeUnstaged: true },
    { label: "Commit Staged Only", includeUnstaged: false },
  ];

  for (const act of actions) {
    const item = document.createElement("button");
    item.type = "button";
    item.className = "right-sidebar-more-item";
    item.setAttribute("role", "menuitem");
    const span = document.createElement("span");
    span.textContent = act.label;
    item.appendChild(span);
    item.addEventListener("click", (event) => {
      event.stopPropagation();
      dismissSecondTopbarMenu();
      reviewState.setCommitIncludeUnstaged(act.includeUnstaged);
      reviewState.openCommitModal();
    });
    menu.appendChild(item);
  }

  menu.addEventListener("click", (event) => {
    event.stopPropagation();
  });

  document.body.appendChild(menu);
  reviewPopoverEl = menu;

  const anchorRect = anchorBtn.getBoundingClientRect();
  const menuRect = menu.getBoundingClientRect();
  const margin = 8;
  const left = Math.max(
    margin,
    Math.min(
      window.innerWidth - (menuRect.width || 180) - margin,
      anchorRect.right - (menuRect.width || 180),
    ),
  );
  menu.style.left = `${Math.round(left)}px`;
  menu.style.top = `${Math.round(anchorRect.bottom + 6)}px`;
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

  if (tab.kind === "artifacts") {
    const doc = resolveArtifactDocument(messagesState.getItems(), {
      title: tab.title,
      filePath: tab.filePath,
    });
    if (doc.markdownContent) {
      const copyMdBtn = document.createElement("button");
      copyMdBtn.type = "button";
      copyMdBtn.className = "right-sidebar-more-item";
      copyMdBtn.setAttribute("role", "menuitem");
      copyMdBtn.appendChild(createIcon("icon-right-sidebar-copy"));
      const label = document.createElement("span");
      label.textContent = "Copy Markdown";
      copyMdBtn.appendChild(label);
      copyMdBtn.addEventListener("click", (event) => {
        event.stopPropagation();
        dismissSecondTopbarMenu();
        void copyTextToClipboard(doc.markdownContent!);
      });
      menu.appendChild(copyMdBtn);
    }
    if (tab.filePath) {
      const openFileBtn = document.createElement("button");
      openFileBtn.type = "button";
      openFileBtn.className = "right-sidebar-more-item";
      openFileBtn.setAttribute("role", "menuitem");
      openFileBtn.appendChild(createIcon("icon-right-sidebar-code"));
      const label = document.createElement("span");
      label.textContent =
        appState.getHostKind() === "vscode" ? "Open in Editor" : "Open in Explorer";
      openFileBtn.appendChild(label);
      openFileBtn.addEventListener("click", (event) => {
        event.stopPropagation();
        dismissSecondTopbarMenu();
        if (tab.filePath) void openArtifactSource(tab.filePath, tab.title);
      });
      menu.appendChild(openFileBtn);
    }
  } else if (tab.filePath) {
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

    const filePath = tab.filePath;
    const workspaceDir = tab.workspaceDir ?? null;
    if (tab.kind === "explorer" && hasUnsavedExplorerFile(filePath, workspaceDir)) {
      const revert = document.createElement("button");
      revert.type = "button";
      revert.className = "right-sidebar-more-item";
      revert.setAttribute("role", "menuitem");
      revert.textContent = "Revert File";
      revert.onclick = async (event) => {
        event.stopPropagation();
        dismissSecondTopbarMenu();
        const sessionId = appState.getActiveSessionId();
        const confirmed = await showConfirmDialog({
          title: "Revert file?",
          message: `Discard your unsaved changes to ${tab.title} and reload the file from disk.`,
          confirmText: "Revert File",
          isDanger: true,
          icon: "warning",
        });
        if (confirmed && sessionId === appState.getActiveSessionId()) {
          discardExplorerDraft(filePath, workspaceDir);
        }
      };
      menu.appendChild(revert);
    }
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
  onRevealDirectory: (path: string) => void,
): void {
  const tab = model.activeTab;
  if (!tab || model.isEmptyState) {
    dismissSecondTopbarMenu();
    container.hidden = true;
    container.replaceChildren();
    return;
  }

  container.hidden = false;
  if (tab.kind === "browser") {
    renderBrowserToolbar(container, tab.id);
    return;
  }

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
          onRevealDirectory(crumb.path);
        }
      });

      nav.appendChild(itemBtn);
    });

    left.appendChild(nav);
  } else if (tab.kind === "review") {
    const revModel = reviewState.buildDisplayModel(messagesState.getItems());
    const wrap = document.createElement("div");
    wrap.className = "review-topbar-left";

    const scopeBtn = document.createElement("button");
    scopeBtn.id = "btn-review-scope";
    scopeBtn.type = "button";
    scopeBtn.className = "review-scope-btn";
    scopeBtn.setAttribute("aria-haspopup", "listbox");
    scopeBtn.setAttribute("aria-expanded", "false");

    const scopeLabel = document.createElement("span");
    scopeLabel.textContent = revModel.scope === "agent_edits" ? "Agent Edits" : "Uncommitted";
    scopeBtn.appendChild(scopeLabel);
    scopeBtn.appendChild(createIcon("icon-right-sidebar-chevron-down"));
    scopeBtn.addEventListener("click", (event) => {
      event.stopPropagation();
      openReviewScopeMenu(scopeBtn);
    });
    wrap.appendChild(scopeBtn);

    const totals = document.createElement("span");
    totals.className = "review-topbar-totals";
    totals.title = "Selected file changes";
    const addTotal = document.createElement("span");
    addTotal.className = "rev-stat-add";
    addTotal.textContent = `+${revModel.totalInsertions}`;
    const delTotal = document.createElement("span");
    delTotal.className = "rev-stat-del";
    delTotal.textContent = `-${revModel.totalDeletions}`;
    totals.append(addTotal, delTotal);
    wrap.appendChild(totals);

    left.appendChild(wrap);
  } else if (tab.kind === "side-chat") {
    const sqModel = sideQuestionState.buildDisplayModel(tab.id, appState.getSelectedModel("work"));
    const title = document.createElement("span");
    title.className = "second-topbar-title";
    title.textContent = sqModel.secondTopbarTitle;
    left.appendChild(title);
  } else if (tab.kind === "terminal") {
    const activeTerm = terminalState.getActiveTerminal();
    const title = document.createElement("span");
    title.className = "second-topbar-title";
    title.textContent = activeTerm?.title || tab.title;
    left.appendChild(title);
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
    toggleExplorerBtn.appendChild(createIcon("icon-sidebar-state"));
    toggleExplorerBtn.addEventListener("click", () => {
      rightSidebarState.toggleExplorerSidebar();
    });
    right.appendChild(toggleExplorerBtn);

    const refreshBtn = document.createElement("button");
    refreshBtn.id = "btn-second-topbar-refresh";
    refreshBtn.type = "button";
    refreshBtn.className = "right-sidebar-topbar-btn";
    refreshBtn.title = "Refresh workspace and file";
    refreshBtn.setAttribute("aria-label", refreshBtn.title);
    refreshBtn.appendChild(createIcon("icon-right-sidebar-refresh"));
    refreshBtn.addEventListener("click", () => {
      onRefreshExplorer();
    });
    right.appendChild(refreshBtn);
  } else if (tab.kind === "review") {
    const revModel = reviewState.buildDisplayModel(messagesState.getItems());
    const splitCommit = document.createElement("div");
    splitCommit.className = "review-commit-split";

    const commitPrimary = document.createElement("button");
    commitPrimary.id = "btn-second-topbar-commit";
    commitPrimary.type = "button";
    commitPrimary.className = "review-commit-primary-btn";
    commitPrimary.title = "Commit changes";
    commitPrimary.textContent = "Commit";
    commitPrimary.addEventListener("click", () => {
      dismissSecondTopbarMenu();
      reviewState.openCommitModal();
    });

    const commitCaret = document.createElement("button");
    commitCaret.id = "btn-second-topbar-commit-options";
    commitCaret.type = "button";
    commitCaret.className = "review-commit-caret-btn";
    commitCaret.title = "Commit options";
    commitCaret.setAttribute("aria-label", "Commit options");
    commitCaret.setAttribute("aria-haspopup", "menu");
    commitCaret.appendChild(createIcon("icon-right-sidebar-chevron-down"));
    commitCaret.addEventListener("click", (event) => {
      event.stopPropagation();
      openCommitCaretMenu(commitCaret);
    });

    const canCommit =
      model.effectiveHostKind === "desktop" &&
      revModel.scope === "uncommitted" &&
      revModel.liveCommitBranch &&
      revModel.allScopeFilesCount &&
      !revModel.commitPending;
    commitPrimary.disabled = commitCaret.disabled = !canCommit;
    if (!canCommit) {
      commitPrimary.title = commitCaret.title = revModel.commitPending
        ? "Commit in progress"
        : "Commit requires uncommitted changes on a branch at the repository root";
    }
    if (model.effectiveHostKind === "desktop") {
      const refresh = document.createElement("button");
      refresh.type = "button";
      refresh.className = "right-sidebar-topbar-btn";
      refresh.title = "Refresh changes";
      refresh.setAttribute("aria-label", refresh.title);
      refresh.appendChild(createIcon("icon-right-sidebar-refresh"));
      refresh.addEventListener("click", () => reviewState.refresh());
      right.appendChild(refresh);
    }
    splitCommit.append(commitPrimary, commitCaret);
    right.appendChild(splitCommit);

    const moreBtn = document.createElement("button");
    moreBtn.id = "btn-second-topbar-more";
    moreBtn.type = "button";
    moreBtn.className = "right-sidebar-topbar-btn";
    moreBtn.title = "Review options";
    moreBtn.setAttribute("aria-label", "Review options");
    moreBtn.setAttribute("aria-haspopup", "menu");
    moreBtn.setAttribute("aria-expanded", "false");
    moreBtn.appendChild(createIcon("icon-right-sidebar-ellipsis-vertical"));
    moreBtn.addEventListener("click", (event) => {
      event.stopPropagation();
      openSecondTopbarMenu(moreBtn, tab, model);
    });
    right.appendChild(moreBtn);

    const searchBtn = document.createElement("button");
    searchBtn.id = "btn-second-topbar-review-search";
    searchBtn.type = "button";
    searchBtn.className = `right-sidebar-topbar-btn ${revModel.searchOpen ? "active" : ""}`;
    searchBtn.title = "Filter changed files";
    searchBtn.setAttribute("aria-label", "Filter changed files");
    searchBtn.setAttribute("aria-pressed", String(revModel.searchOpen));
    searchBtn.appendChild(createIcon("icon-right-sidebar-search"));
    searchBtn.addEventListener("click", () => {
      if (!reviewState.isSidebarOpen()) {
        reviewState.toggleSidebar();
      }
      reviewState.toggleSearch();
    });
    right.appendChild(searchBtn);

    const toggleRevExplorerBtn = document.createElement("button");
    toggleRevExplorerBtn.id = "btn-second-topbar-toggle-rev-explorer";
    toggleRevExplorerBtn.type = "button";
    toggleRevExplorerBtn.className = `right-sidebar-topbar-btn ${
      revModel.sidebarOpen ? "active" : ""
    }`;
    toggleRevExplorerBtn.title = revModel.sidebarOpen
      ? "Hide Changes Explorer"
      : "Show Changes Explorer";
    toggleRevExplorerBtn.setAttribute("aria-label", toggleRevExplorerBtn.title);
    toggleRevExplorerBtn.setAttribute("aria-pressed", String(revModel.sidebarOpen));
    toggleRevExplorerBtn.appendChild(createIcon("icon-sidebar-state"));
    toggleRevExplorerBtn.addEventListener("click", () => {
      reviewState.toggleSidebar();
    });
    right.appendChild(toggleRevExplorerBtn);
  } else if (tab.kind === "side-chat") {
    const newSideBtn = document.createElement("button");
    newSideBtn.id = "btn-second-topbar-new-side-question";
    newSideBtn.type = "button";
    newSideBtn.className = "right-sidebar-topbar-btn";
    newSideBtn.title = "New Side Question";
    newSideBtn.setAttribute("aria-label", "New Side Question");
    newSideBtn.appendChild(createIcon("icon-right-sidebar-message-square-plus"));
    newSideBtn.addEventListener("click", () => {
      rightSidebarState.openTab({ kind: "side-chat", forceNew: true });
    });
    right.appendChild(newSideBtn);

    const deleteSideBtn = document.createElement("button");
    deleteSideBtn.id = "btn-second-topbar-delete-side-question";
    deleteSideBtn.type = "button";
    deleteSideBtn.className = "right-sidebar-topbar-btn";
    deleteSideBtn.title = "Delete Side Question";
    deleteSideBtn.setAttribute("aria-label", "Delete Side Question");
    deleteSideBtn.appendChild(createIcon("icon-right-sidebar-trash"));
    deleteSideBtn.addEventListener("click", () => void deleteSideQuestion(tab.id));
    right.appendChild(deleteSideBtn);
  } else if (tab.kind === "terminal") {
    const newTermBtn = document.createElement("button");
    newTermBtn.id = "btn-second-topbar-new-terminal";
    newTermBtn.type = "button";
    newTermBtn.className = "right-sidebar-topbar-btn";
    newTermBtn.title = "New Terminal";
    newTermBtn.setAttribute("aria-label", "New Terminal");
    newTermBtn.appendChild(createIcon("icon-right-sidebar-plus"));
    newTermBtn.addEventListener("click", () => {
      const created = terminalState.createTerminal(appState.getActiveWorkspaceDir());
      rightSidebarState.updateTabTitle(tab.id, created.title);
    });
    right.appendChild(newTermBtn);

    const toggleDrawerBtn = document.createElement("button");
    toggleDrawerBtn.id = "btn-second-topbar-toggle-terminals";
    toggleDrawerBtn.type = "button";
    const isDrawerOpen = terminalState.isSidebarOpen();
    toggleDrawerBtn.className = `right-sidebar-topbar-btn ${isDrawerOpen ? "active" : ""}`;
    toggleDrawerBtn.title = isDrawerOpen ? "Hide Terminals List" : "Show Terminals List";
    toggleDrawerBtn.setAttribute("aria-label", toggleDrawerBtn.title);
    toggleDrawerBtn.setAttribute("aria-pressed", String(isDrawerOpen));
    toggleDrawerBtn.appendChild(createIcon("icon-sidebar-state icon-sidebar-state-right"));
    toggleDrawerBtn.addEventListener("click", () => {
      terminalState.toggleSidebar();
    });
    right.appendChild(toggleDrawerBtn);
  } else if (tab.kind === "artifacts") {
    const moreBtn = document.createElement("button");
    moreBtn.id = "btn-second-topbar-more";
    moreBtn.type = "button";
    moreBtn.className = "right-sidebar-topbar-btn";
    moreBtn.title = "Artifact options";
    moreBtn.setAttribute("aria-label", "Artifact options");
    moreBtn.setAttribute("aria-haspopup", "menu");
    moreBtn.setAttribute("aria-expanded", "false");
    moreBtn.appendChild(createIcon("icon-right-sidebar-ellipsis-vertical"));
    moreBtn.addEventListener("click", (event) => {
      event.stopPropagation();
      openSecondTopbarMenu(moreBtn, tab, model);
    });
    right.appendChild(moreBtn);

    const refreshBtn = document.createElement("button");
    refreshBtn.id = "btn-second-topbar-refresh-artifact";
    refreshBtn.type = "button";
    refreshBtn.className = "right-sidebar-topbar-btn";
    refreshBtn.title = "Refresh artifact";
    refreshBtn.setAttribute("aria-label", "Refresh artifact");
    refreshBtn.appendChild(createIcon("icon-right-sidebar-refresh"));
    refreshBtn.addEventListener("click", () => {
      rightSidebarState.selectTab(tab.id);
      onRefreshExplorer();
    });
    right.appendChild(refreshBtn);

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
