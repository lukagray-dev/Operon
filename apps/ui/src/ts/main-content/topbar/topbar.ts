/**
 * Cross-Surface Main Content Topbar Controller (`apps/ui/src/ts/main-content/topbar/topbar.ts`).
 *
 * Renders and synchronizes `#main-content-topbar` across Desktop, Mobile, VS Code,
 * and Chrome using `appState` and `sidebarState`:
 * - Mobile: 3-capsule Liquid Glass bar (`[Sidebar] [Operon <Mode> | Title] [•••/Settings | New Chat]`).
 * - Desktop: Left session title (hidden when idle); Right `•••`, Share, Summary, Right Sidebar.
 * - VS Code & Chrome: Left sidebar toggle + title (when open); Right `•••`, New Chat, Right Sidebar.
 */

import { refreshSidebarContent } from "../../left-sidebar/sidebar.js";
import { sidebarState } from "../../left-sidebar/state.js";
import { showActionDialog, showPromptDialog } from "../../shared/dialog.js";
import { appState } from "../../shared/state.js";
import type { HostKind } from "../../shared/types.js";
import {
  createSessionIpc,
  getSessionBundleIpc,
  renameSessionIpc,
  saveSessionFileIpc,
  shareSessionFileIpc,
} from "./ipc.js";
import {
  dismissTopbarMenus,
  handleTopbarMenuKeydown,
  toggleTopbarMoreMenu,
  writeClipboardText,
} from "./menu.js";
import {
  buildSessionDeeplink,
  buildTopbarDisplayModel,
  resolveTopbarNewChatTarget,
} from "./state.js";
import type { TopbarDisplayModel } from "./types.js";

let currentModel: TopbarDisplayModel | null = null;
let shareFeedbackTimer: number | undefined;

function getCurrentDisplayModel(): TopbarDisplayModel {
  currentModel = buildTopbarDisplayModel(appState.getSnapshot(), sidebarState.getSessions());
  return currentModel;
}

/** Syncs all DOM text, `[hidden]` flags, and active pill states with the computed display model. */
function renderTopbar(): void {
  const model = getCurrentDisplayModel();

  const leftTitle = document.getElementById("topbar-session-title");
  if (leftTitle) {
    leftTitle.hidden = !model.showLeftTitle;
    leftTitle.textContent = model.showLeftTitle ? model.sessionTitle : "";
    if (model.showLeftTitle) {
      leftTitle.setAttribute("title", `${model.sessionTitle} (Double-click to rename)`);
    } else {
      leftTitle.removeAttribute("title");
    }
  }

  const mobileModeTitle = document.getElementById("topbar-mobile-mode-title");
  const mobileModeValue = document.getElementById("topbar-mobile-mode-value");
  const mobileSessionTitle = document.getElementById("topbar-mobile-session-title");
  if (mobileModeTitle && mobileModeValue && mobileSessionTitle) {
    mobileModeTitle.hidden = !model.showMobileModeTitle;
    mobileModeValue.textContent = model.mobileModeLabel;
    mobileModeValue.classList.toggle("is-research", model.isResearchMode);
    mobileModeValue.classList.toggle("is-work", !model.isResearchMode);

    mobileSessionTitle.hidden = !model.showMobileSessionTitle;
    mobileSessionTitle.textContent = model.showMobileSessionTitle ? model.sessionTitle : "";
  }

  const moreBtn = document.getElementById("btn-topbar-more");
  if (moreBtn) {
    moreBtn.hidden = !model.showMoreButton;
    if (!model.showMoreButton) {
      dismissTopbarMenus();
    }
  }

  const settingsBtn = document.getElementById("btn-topbar-settings");
  if (settingsBtn) {
    settingsBtn.hidden = !model.showSettingsButton;
  }

  const newChatBtn = document.getElementById("btn-topbar-new-chat");
  if (newChatBtn) {
    newChatBtn.hidden = !model.showNewChatButton;
  }

  const shareBtn = document.getElementById("btn-topbar-share");
  if (shareBtn) {
    shareBtn.hidden = !model.showShareButton;
  }

  const summaryBtn = document.getElementById("btn-topbar-summary");
  if (summaryBtn) {
    summaryBtn.hidden = !model.showSummaryButton;
    summaryBtn.classList.toggle("active", model.summaryActive);
    summaryBtn.setAttribute("aria-pressed", String(model.summaryActive));
  }

  const rightSidebarBtn = document.getElementById("btn-topbar-right-sidebar");
  if (rightSidebarBtn) {
    rightSidebarBtn.hidden = !model.showRightSidebarButton;
    rightSidebarBtn.classList.toggle("active", model.rightSidebarActive);
    rightSidebarBtn.setAttribute("aria-pressed", String(model.rightSidebarActive));
    const label = model.rightSidebarActive ? "Hide right sidebar" : "Show right sidebar";
    rightSidebarBtn.setAttribute("aria-label", label);
    rightSidebarBtn.setAttribute("data-tooltip", label);
  }
}

function showShareCopiedFeedback(): void {
  const shareIcon = document.getElementById("icon-topbar-share");
  if (!shareIcon) {
    return;
  }
  window.clearTimeout(shareFeedbackTimer);
  shareIcon.classList.remove("icon-topbar-share");
  shareIcon.classList.add("icon-topbar-check");
  shareFeedbackTimer = window.setTimeout(() => {
    shareIcon.classList.remove("icon-topbar-check");
    shareIcon.classList.add("icon-topbar-share");
  }, 1500);
}

function downloadJsonInBrowser(filename: string, content: string): void {
  const blob = new Blob([content], { type: "application/json;charset=utf-8" });
  const url = URL.createObjectURL(blob);
  const a = document.createElement("a");
  a.href = url;
  a.download = filename;
  document.body.appendChild(a);
  a.click();
  a.remove();
  URL.revokeObjectURL(url);
}

async function handleShareSessionJson(sessionId: string): Promise<void> {
  const bundle = await getSessionBundleIpc(sessionId);
  const baseName = (bundle.title || sessionId).replace(/[<>:"/\\|?*\x00-\x1f]+/g, "_").trim();
  const filename = `${baseName || "conversation"}.json`;
  const jsonContent = JSON.stringify(bundle, null, 2);

  const choice = await showActionDialog({
    title: "Share conversation",
    message: filename,
    icon: "share",
    options: [
      ...(navigator.userAgent.includes("Windows") ? [{
        value: "native_share",
        label: "Share with Windows",
        iconClass: "icon-dialog-share",
      }] : []),
      {
        value: "save_json",
        label: "Save JSON file",
        iconClass: "icon-dialog-download",
      },
      {
        value: "copy_json",
        label: "Copy JSON",
        iconClass: "icon-dialog-copy",
      },
      {
        value: "copy_link",
        label: "Copy conversation link",
        iconClass: "icon-dialog-link",
      },
    ],
  });

  if (!choice) {
    return;
  }

  switch (choice) {
    case "native_share": {
      try {
        const res = await shareSessionFileIpc(filename, bundle.title || filename, jsonContent);
        if (!res.supported) throw new Error("Windows sharing is unavailable on this device.");
      } catch (err) {
        await showActionDialog({
          title: "Could not open Windows Share",
          message: err instanceof Error ? err.message : String(err),
          options: [],
        });
      }
      break;
    }
    case "save_json": {
      try {
        const res = await saveSessionFileIpc(filename, jsonContent);
        if (!res.supported) {
          downloadJsonInBrowser(filename, jsonContent);
        } else if (!res.saved) {
          return;
        }
      } catch {
        downloadJsonInBrowser(filename, jsonContent);
      }
      showShareCopiedFeedback();
      break;
    }
    case "copy_json":
    case "copy_link":
      try {
        await writeClipboardText(choice === "copy_json" ? jsonContent : buildSessionDeeplink(sessionId));
        showShareCopiedFeedback();
      } catch {
        await showActionDialog({ title: "Could not copy to clipboard", options: [] });
      }
      break;
  }
}

function focusPromptComposerIfDesktopLike(): void {
  if (appState.getHostKind() === "mobile") {
    return;
  }
  const textarea = document.getElementById("prompt-textarea") as HTMLTextAreaElement | null;
  textarea?.focus();
}

function triggerTopbarNewChat(): void {
  dismissTopbarMenus();
  const target = resolveTopbarNewChatTarget(appState.getSnapshot(), sidebarState.getSessions());
  void createSessionIpc(target.mode, target.workspaceDir)
    .then(async (created) => {
      appState.setActiveMode(created.mode);
      appState.selectSession(created.id, created.workspace_dir);
      await refreshSidebarContent();
      focusPromptComposerIfDesktopLike();
    })
    .catch((err) => {
      console.warn("[Topbar] New conversation failed:", err);
    });
}

function setupButtons(): void {
  const moreBtn = document.getElementById("btn-topbar-more");
  moreBtn?.addEventListener("click", (event) => {
    event.stopPropagation();
    const model = getCurrentDisplayModel();
    toggleTopbarMoreMenu(moreBtn, model);
  });

  document.getElementById("btn-topbar-settings")?.addEventListener("click", () => {
    dismissTopbarMenus();
    appState.setSettingsOpen(true);
  });

  document.getElementById("btn-topbar-new-chat")?.addEventListener("click", () => {
    triggerTopbarNewChat();
  });

  document.getElementById("btn-topbar-share")?.addEventListener("click", () => {
    const activeId = appState.getActiveSessionId();
    if (!activeId) {
      return;
    }
    void handleShareSessionJson(activeId).catch((err) => {
      console.warn("[Topbar] Share failed:", err);
    });
  });

  document.getElementById("btn-topbar-summary")?.addEventListener("click", () => {
    const model = getCurrentDisplayModel();
    if (!model.showSummaryButton) {
      return;
    }
    appState.toggleOverview();
  });

  document.getElementById("btn-topbar-right-sidebar")?.addEventListener("click", () => {
    appState.toggleRightSidebar();
  });
}

function setupInlineRename(): void {
  const titleEl = document.getElementById("topbar-session-title");
  if (!titleEl) {
    return;
  }

  titleEl.addEventListener("dblclick", () => {
    const model = getCurrentDisplayModel();
    if (!model.activeSession) {
      return;
    }
    const targetSession = model.activeSession;
    void showPromptDialog({
      title: "Rename Conversation",
      message: "Enter a new title for this conversation:",
      defaultValue: targetSession.title,
      placeholder: "Conversation title",
      confirmText: "Rename",
      icon: "pencil",
    }).then(async (nextTitle) => {
      if (nextTitle && nextTitle.trim() && nextTitle.trim() !== targetSession.title) {
        await renameSessionIpc(targetSession.id, nextTitle.trim());
        await refreshSidebarContent();
      }
    });
  });
}

/** Initializes the cross-surface Main Content Topbar and binds global menu dismissal. */
export function initTopbar(_host: HostKind): void {
  setupButtons();
  setupInlineRename();
  renderTopbar();

  appState.subscribe(() => {
    renderTopbar();
  });

  sidebarState.subscribe(() => {
    renderTopbar();
  });

  window.addEventListener("click", () => {
    dismissTopbarMenus();
  });

  window.addEventListener("resize", () => {
    dismissTopbarMenus();
  });

  window.addEventListener("keydown", (event: KeyboardEvent) => {
    handleTopbarMenuKeydown(event);
  });

  window.addEventListener("message", (event: MessageEvent) => {
    const payload = event.data as { type?: string; workspaceDir?: string | null } | null;
    if (payload?.type === "operon.host.new_conversation") {
      if (appState.getHostKind() === "vscode" && "workspaceDir" in payload) {
        appState.setHostWorkspaceDir(payload.workspaceDir ?? null);
      }
      triggerTopbarNewChat();
    }
  });
}
