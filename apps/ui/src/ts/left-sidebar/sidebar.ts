/**
 * Cross-Surface Left Sidebar Controller (`apps/ui/src/ts/left-sidebar/sidebar.ts`).
 *
 * Responsibilities:
 * - Renders the `Operon Work >` / `Operon Research >` mode switcher dropdown
 *   (Work in gray, Research in blue, Operon in white) synced with `appState`.
 * - Renders `New conversation`, search input, `Schedule` button, and grouped
 *   `Projects` / `Chats` / `Connectors` sections from `session.list`.
 * - Implements the Google Auth / Profile footer (`Sign-In/Up with Google` when
 *   signed out, profile avatar + Liquid Glass dropup with `Settings` & red
 *   `Sign Out` when signed in).
 * - Adapts drawer behavior across `desktop` (docked + resizable), `mobile`
 *   (ChatGPT-style push drawer + swipe gesture + top-left capsule trigger),
 *   and `vscode` / `chrome` (40% overlay drawer + top-left trigger).
 */

import { formatRpcErrorMessage } from "../shared/authError.js";
import { resolveSafeAvatarUrl } from "../shared/avatar.js";
import { resolveAssetUrl } from "../shared/host.js";
import { showConfirmDialog, showPromptDialog, showSelectDialog } from "../shared/dialog.js";
import { pickDirectoryWithFallback } from "../shared/directoryPicker.js";
import { resolveTopbarNewChatTarget } from "../main-content/topbar/state.js";
import { getRpc } from "../shared/rpc.js";
import { appState, type AppStateSnapshot } from "../shared/state.js";
import type { HostKind, SessionMode, SessionSummary } from "../shared/types.js";
import { setupMobilePushDrawerGesture } from "./drawerGesture.js";
import {
  createSessionIpc,
  deleteSessionIpc,
  forkSessionIpc,
  getAuthStatusIpc,
  listSessionsIpc,
  moveSessionIpc,
  pinSessionIpc,
  renameSessionIpc,
  signInGoogleIpc,
  signOutGoogleIpc,
} from "./ipc.js";
import { buildSidebarRenderModel, sidebarState } from "./state.js";
import type { SidebarProjectGroup } from "./types.js";

const DESKTOP_COMPACT_BREAKPOINT_PX = 680;

let activeContextMenu: HTMLElement | null = null;
let modeDropdownOpen = false;
let profileDropupOpen = false;
let desktopCompactActive = false;
let desktopAutoCollapsed = false;
let pointerInBrand = false;
let pointerInSidebar = false;
let hoverCloseTimer: number | undefined;

function isCompactDesktopViewport(): boolean {
  return appState.getHostKind() === "desktop" && window.innerWidth <= DESKTOP_COMPACT_BREAKPOINT_PX;
}

function shouldAutoCloseSidebarDrawer(): boolean {
  return appState.getHostKind() !== "desktop" || isCompactDesktopViewport();
}

function closeHoverOverlayImmediately(): void {
  if (hoverCloseTimer !== undefined) {
    window.clearTimeout(hoverCloseTimer);
    hoverCloseTimer = undefined;
  }
  document.getElementById("main-viewport")?.classList.remove("is-desktop-hover-sidebar");
}

/** Closes any floating `...` session context menu currently attached to `document.body`. */
export function dismissContextMenu(): void {
  if (activeContextMenu) {
    activeContextMenu.remove();
    activeContextMenu = null;
  }
}

function closeSidebarPopovers(): void {
  let changed = false;
  if (modeDropdownOpen) {
    modeDropdownOpen = false;
    changed = true;
  }
  if (profileDropupOpen) {
    profileDropupOpen = false;
    changed = true;
  }
  if (changed) {
    syncPopoverClasses();
  }
}

function syncPopoverClasses(): void {
  const modeBtn = document.getElementById("btn-sidebar-mode");
  const modeDropdown = document.getElementById("sidebar-mode-dropdown");
  modeBtn?.classList.toggle("active", modeDropdownOpen);
  modeBtn?.setAttribute("aria-expanded", String(modeDropdownOpen));
  modeDropdown?.classList.toggle("open", modeDropdownOpen);

  const profileBtn = document.getElementById("btn-sidebar-profile");
  const profileDropup = document.getElementById("sidebar-profile-dropup");
  profileBtn?.classList.toggle("active", profileDropupOpen);
  profileBtn?.setAttribute("aria-expanded", String(profileDropupOpen));
  profileDropup?.classList.toggle("open", profileDropupOpen);
}

/** Reloads the session manifest (`session.list`) and Google auth state (`auth.status`). */
export async function refreshSidebarContent(): Promise<void> {
  const isRemoteMobile =
    appState.getHostKind() === "mobile" && appState.getRemoteStatus().connected;

  if (isRemoteMobile) {
    const [researchRes, workRes, authResult] = await Promise.allSettled([
      listSessionsIpc("research"),
      listSessionsIpc("work"),
      getAuthStatusIpc(),
    ]);

    const merged: SessionSummary[] = [];
    const seen = new Set<string>();
    for (const res of [workRes, researchRes]) {
      if (res.status === "fulfilled") {
        for (const item of res.value) {
          if (!seen.has(item.id)) {
            seen.add(item.id);
            merged.push(item);
          }
        }
      }
    }
    if (researchRes.status === "fulfilled" || workRes.status === "fulfilled") {
      sidebarState.setSessions(merged);
    }
    if (authResult.status === "fulfilled") {
      appState.setAuthAccount(authResult.value.signed_in ? authResult.value.account : null);
    }
    return;
  }

  const [sessionsResult, authResult] = await Promise.allSettled([
    listSessionsIpc(),
    getAuthStatusIpc(),
  ]);

  if (sessionsResult.status === "fulfilled") {
    sidebarState.setSessions(sessionsResult.value);
  }
  if (authResult.status === "fulfilled") {
    appState.setAuthAccount(authResult.value.signed_in ? authResult.value.account : null);
  }
}

/** Synchronizes sidebar visibility, drawer transforms, mode heading, and profile UI with `appState`. */
function syncSidebarWithAppState(snapshot: AppStateSnapshot, host: HostKind): void {
  const viewport = document.getElementById("main-viewport");
  const sidebar = document.getElementById("left-sidebar");
  const toggleIcon = document.getElementById("main-sidebar-toggle-icon");

  if (host === "desktop") {
    const compact = isCompactDesktopViewport();
    viewport?.classList.toggle("is-desktop-compact", compact);
    if (compact) {
      sidebar?.classList.remove("collapsed");
      viewport?.classList.toggle("is-drawer-open", snapshot.sidebarOpen);
      if (snapshot.sidebarOpen) {
        closeHoverOverlayImmediately();
      }
    } else {
      sidebar?.classList.toggle("collapsed", !snapshot.sidebarOpen);
      viewport?.classList.remove("is-drawer-open");
      closeHoverOverlayImmediately();
      if (snapshot.sidebarOpen) {
        desktopAutoCollapsed = false;
      }
    }
  } else {
    viewport?.classList.toggle("is-drawer-open", snapshot.sidebarOpen);
    if (host === "mobile" && viewport && !viewport.classList.contains("is-dragging")) {
      viewport.style.setProperty("--drawer-progress", snapshot.sidebarOpen ? "1" : "0");
    }
  }

  if (toggleIcon) {
    toggleIcon.classList.toggle("icon-sidebar-toggle-opened", snapshot.sidebarOpen);
    toggleIcon.classList.toggle("icon-sidebar-toggle-closed", !snapshot.sidebarOpen);
  }

  // Update `Operon Work >` vs `Operon Research >` heading & dropdown checkmarks.
  const modeLabel = document.getElementById("sidebar-mode-label");
  if (modeLabel) {
    const isResearch = snapshot.activeMode === "research";
    modeLabel.textContent = isResearch ? "Research" : "Work";
    modeLabel.classList.toggle("is-research", isResearch);
    modeLabel.classList.toggle("is-work", !isResearch);
  }

  const workOpt = document.getElementById("sidebar-mode-opt-work");
  const researchOpt = document.getElementById("sidebar-mode-opt-research");
  workOpt?.classList.toggle("is-checked", snapshot.activeMode === "work");
  workOpt?.setAttribute("aria-checked", String(snapshot.activeMode === "work"));
  researchOpt?.classList.toggle("is-checked", snapshot.activeMode === "research");
  researchOpt?.setAttribute("aria-checked", String(snapshot.activeMode === "research"));

  const scheduleBtn = document.getElementById("btn-sidebar-schedule");
  if (scheduleBtn) {
    // Schedule is a Work-only feature and must stay hidden in Research mode.
    scheduleBtn.hidden = snapshot.hostKind !== "desktop" || snapshot.activeMode === "research";
    scheduleBtn.classList.toggle("active", snapshot.settingsOpen && snapshot.activeSettingsTab === "schedule");
  }

  document.getElementById("btn-sidebar-library")?.classList.toggle("active", snapshot.libraryOpen);
  document
    .getElementById("btn-sidebar-connectors")
    ?.classList.toggle(
      "active",
      snapshot.settingsOpen && snapshot.activeSettingsTab === "connectors",
    );

  // Sync Google Sign-In/Up button vs Signed-In Profile footer.
  const authBtn = document.getElementById("btn-sidebar-auth");
  const profileBtn = document.getElementById("btn-sidebar-profile");
  const avatarImg = document.getElementById("sidebar-profile-avatar") as HTMLImageElement | null;
  const profileName = document.getElementById("sidebar-profile-name");
  const profileEmail = document.getElementById("sidebar-profile-email");

  if (snapshot.authAccount) {
    if (authBtn) authBtn.hidden = true;
    if (profileBtn) profileBtn.hidden = false;
    if (avatarImg) {
      const fallbackAvatar = resolveAssetUrl("./assets/icons/left-sidebar/user.svg");
      const rawAvatar = snapshot.authAccount.avatar_url || fallbackAvatar;
      avatarImg.referrerPolicy = "no-referrer";
      if (avatarImg.dataset.avatarRaw !== rawAvatar) {
        avatarImg.dataset.avatarRaw = rawAvatar;
        avatarImg.src = fallbackAvatar;
        void resolveSafeAvatarUrl(rawAvatar, snapshot.hostKind, fallbackAvatar).then((resolved) => {
          if (avatarImg.dataset.avatarRaw === rawAvatar) {
            avatarImg.src = resolved;
          }
        });
      }
      avatarImg.alt = snapshot.authAccount.name;
    }
    if (profileName) profileName.textContent = snapshot.authAccount.name;
    if (profileEmail) profileEmail.textContent = snapshot.authAccount.email;
  } else {
    if (authBtn) authBtn.hidden = false;
    if (profileBtn) profileBtn.hidden = true;
    if (profileDropupOpen) {
      profileDropupOpen = false;
      syncPopoverClasses();
    }
  }
}

function setupModeDropdown(): void {
  const modeBtn = document.getElementById("btn-sidebar-mode");
  const modeDropdown = document.getElementById("sidebar-mode-dropdown");
  const workOpt = document.getElementById("sidebar-mode-opt-work");
  const researchOpt = document.getElementById("sidebar-mode-opt-research");

  modeBtn?.addEventListener("click", (event) => {
    event.stopPropagation();
    dismissContextMenu();
    profileDropupOpen = false;
    modeDropdownOpen = !modeDropdownOpen;
    syncPopoverClasses();
  });

  modeDropdown?.addEventListener("click", (event) => {
    event.stopPropagation();
  });

  const handleSelectMode = (targetMode: SessionMode) => {
    modeDropdownOpen = false;
    syncPopoverClasses();
    const prevMode = appState.getActiveMode();
    if (appState.setActiveMode(targetMode) && prevMode !== targetMode) {
      const activeId = appState.getActiveSessionId();
      if (activeId) {
        const belongsToResearch = activeId.startsWith("res_");
        if ((targetMode === "work" && belongsToResearch) || (targetMode === "research" && !belongsToResearch)) {
          appState.selectSession(null, null);
        }
      }
    }
  };

  workOpt?.addEventListener("click", () => handleSelectMode("work"));
  researchOpt?.addEventListener("click", () => handleSelectMode("research"));
}

function setupTopActions(): void {
  const focusComposerIfNonMobile = () => {
    if (appState.getHostKind() !== "mobile") {
      (document.getElementById("prompt-textarea") as HTMLTextAreaElement | null)?.focus();
    }
  };

  // Top-level `#btn-new-chat` delegates to `resolveTopbarNewChatTarget`:
  // - On VS Code (Work mode) with an open folder, starts under `hostWorkspaceDir`.
  // - On Desktop / Chrome / Mobile (or VS Code with no folder open), starts a non-project chat (`null`).
  // - `#btn-add-general-chat` (Chats section `+`) ALWAYS starts a non-project Work chat (`null`).
  const handleNewConversation = async (forceStandaloneWork: boolean = false) => {
    const target = forceStandaloneWork
      ? { mode: "work" as const, workspaceDir: null }
      : resolveTopbarNewChatTarget(appState.getSnapshot(), sidebarState.getSessions());
    appState.setActiveMode(target.mode);
    const created = await createSessionIpc(target.mode, target.workspaceDir);
    appState.selectSession(created.id, created.workspace_dir);
    if (shouldAutoCloseSidebarDrawer()) {
      appState.setSidebarOpen(false);
      closeHoverOverlayImmediately();
    }
    await refreshSidebarContent();
    focusComposerIfNonMobile();
  };

  document.getElementById("btn-new-chat")?.addEventListener("click", () => {
    void handleNewConversation(false).catch((err) => {
      console.warn("[LeftSidebar] New conversation failed:", err);
    });
  });

  document.getElementById("btn-add-general-chat")?.addEventListener("click", (event) => {
    event.stopPropagation();
    void handleNewConversation(true).catch((err) => {
      console.warn("[LeftSidebar] Quick new conversation failed:", err);
    });
  });

  document.getElementById("btn-sidebar-schedule")?.addEventListener("click", () => {
    if (appState.getHostKind() === "desktop") appState.openSettings("schedule");
    if (shouldAutoCloseSidebarDrawer()) {
      appState.setSidebarOpen(false);
      closeHoverOverlayImmediately();
    }
  });

  document.getElementById("btn-sidebar-library")?.addEventListener("click", () => {
    appState.toggleLibrary();
    if (shouldAutoCloseSidebarDrawer()) {
      appState.setSidebarOpen(false);
      closeHoverOverlayImmediately();
    }
  });

  document.getElementById("btn-sidebar-connectors")?.addEventListener("click", () => {
    appState.openSettings("connectors");
    if (shouldAutoCloseSidebarDrawer()) {
      appState.setSidebarOpen(false);
      closeHoverOverlayImmediately();
    }
  });

  document.getElementById("btn-add-project")?.addEventListener("click", async (event) => {
    event.stopPropagation();
    const selectedPath = await pickDirectoryWithFallback({
      title: "Select Project Folder",
    });
    if (selectedPath && selectedPath.trim()) {
      const created = await createSessionIpc("work", selectedPath.trim());
      appState.selectSession(created.id, created.workspace_dir);
      await refreshSidebarContent();
    }
  });
}

function setupSearch(): void {
  const searchBtn = document.getElementById("btn-sidebar-search");
  const searchContainer = document.getElementById("sidebar-search-container");
  const input = document.getElementById("sidebar-search-input") as HTMLInputElement | null;
  const clearBtn = document.getElementById("btn-search-clear");
  if (!searchBtn || !searchContainer || !input) {
    return;
  }

  let debounceTimer: number | undefined;

  const setSearchOpen = (open: boolean) => {
    searchContainer.hidden = !open;
    searchBtn.classList.toggle("active", open);
    searchBtn.setAttribute("aria-expanded", String(open));
  };

  const openSearchField = () => {
    setSearchOpen(true);
    input.focus();
  };

  const closeAndClearSearch = () => {
    window.clearTimeout(debounceTimer);
    input.value = "";
    sidebarState.setSearchQuery("");
    setSearchOpen(false);
  };

  searchBtn.addEventListener("click", (event) => {
    event.stopPropagation();
    if (searchContainer.hidden) {
      openSearchField();
    } else {
      closeAndClearSearch();
    }
  });

  input.addEventListener("input", () => {
    const value = input.value;
    window.clearTimeout(debounceTimer);
    debounceTimer = window.setTimeout(() => {
      sidebarState.setSearchQuery(value);
    }, 120);
  });

  input.addEventListener("keydown", (event: KeyboardEvent) => {
    if (event.key === "Escape") {
      event.preventDefault();
      event.stopPropagation();
      closeAndClearSearch();
    }
  });

  input.addEventListener("blur", () => {
    // Collapse back when empty unless the user clicked the header toggle/clear button.
    window.setTimeout(() => {
      const active = document.activeElement;
      if (active === clearBtn || active === searchBtn) {
        return;
      }
      if (!input.value.trim()) {
        closeAndClearSearch();
      }
    }, 0);
  });

  clearBtn?.addEventListener("click", (event) => {
    event.stopPropagation();
    closeAndClearSearch();
  });
}

function setupSectionCollapseToggles(): void {
  document.getElementById("header-projects")?.addEventListener("click", () => {
    sidebarState.toggleProjectsCollapsed();
  });
  document.getElementById("header-chats")?.addEventListener("click", () => {
    sidebarState.toggleChatsCollapsed();
  });
  document.getElementById("header-connectors")?.addEventListener("click", () => {
    sidebarState.toggleConnectorsCollapsed();
  });
}

let authRequestInFlight = false;

function setupProfileFooter(): void {
  const authBtn = document.getElementById("btn-sidebar-auth") as HTMLButtonElement | null;
  const profileBtn = document.getElementById("btn-sidebar-profile");
  const profileDropup = document.getElementById("sidebar-profile-dropup");
  const settingsItem = document.getElementById("profile-menu-settings");
  const signOutItem = document.getElementById("profile-menu-signout");

  authBtn?.addEventListener("click", () => {
    if (authRequestInFlight) {
      return;
    }
    authRequestInFlight = true;
    authBtn.disabled = true;

    void signInGoogleIpc()
      .then((res) => {
        appState.setAuthAccount(res.signed_in ? res.account : null);
      })
      .catch(async (err) => {
        console.warn("[LeftSidebar] Google Sign-In/Up failed:", err);
        await showConfirmDialog({
          icon: "warning",
          title: "Google Sign-In Failed",
          message: formatRpcErrorMessage(err),
          confirmText: "Close",
          hideCancel: true,
        });
      })
      .finally(() => {
        authRequestInFlight = false;
        authBtn.disabled = false;
      });
  });

  profileBtn?.addEventListener("click", (event) => {
    event.stopPropagation();
    dismissContextMenu();
    modeDropdownOpen = false;
    profileDropupOpen = !profileDropupOpen;
    syncPopoverClasses();
  });

  profileDropup?.addEventListener("click", (event) => {
    event.stopPropagation();
  });

  settingsItem?.addEventListener("click", () => {
    profileDropupOpen = false;
    syncPopoverClasses();
    appState.setSettingsOpen(true);
    if (shouldAutoCloseSidebarDrawer()) {
      appState.setSidebarOpen(false);
      closeHoverOverlayImmediately();
    }
  });

  signOutItem?.addEventListener("click", () => {
    profileDropupOpen = false;
    syncPopoverClasses();
    void signOutGoogleIpc()
      .then(() => {
        appState.setAuthAccount(null);
      })
      .catch((err) => {
        console.warn("[LeftSidebar] Google Sign-Out failed:", err);
      });
  });
}

function setupDrawerTriggers(host: HostKind): void {
  const mainToggleBtn = document.getElementById("btn-main-sidebar-toggle");
  const backdrop = document.getElementById("drawer-backdrop");

  mainToggleBtn?.addEventListener("click", (event) => {
    event.stopPropagation();
    appState.toggleSidebar();
  });

  backdrop?.addEventListener("click", () => {
    appState.setSidebarOpen(false);
  });

  if (host === "mobile") {
    setupMobilePushDrawerGesture(
      () => appState.getSidebarOpen(),
      (open) => appState.setSidebarOpen(open),
    );
  }
}

function setupDesktopResizeHandle(host: HostKind): void {
  if (host !== "desktop") {
    return;
  }

  const handle = document.getElementById("sidebar-resize-handle");
  const sidebar = document.getElementById("left-sidebar");
  if (!handle || !sidebar) {
    return;
  }

  let isResizing = false;
  let startX = 0;
  let startWidth = 288;

  handle.addEventListener("mousedown", (event: MouseEvent) => {
    if (isCompactDesktopViewport()) {
      return;
    }
    isResizing = true;
    startX = event.clientX;
    startWidth = sidebar.getBoundingClientRect().width;
    handle.classList.add("resizing");
    document.body.style.cursor = "ew-resize";
  });

  window.addEventListener("mousemove", (event: MouseEvent) => {
    if (!isResizing) {
      return;
    }
    const maxAllowed = Math.max(200, Math.min(450, Math.floor(window.innerWidth * 0.75)));
    const clamped = Math.max(200, Math.min(maxAllowed, startWidth + (event.clientX - startX)));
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

/** Creates a single conversation row safely using `textContent` (no XSS-prone HTML strings). */
function createSessionRow(
  session: SessionSummary,
  leadingIconClass: string | null,
  availableProjects: SidebarProjectGroup[],
): HTMLDivElement {
  const row = document.createElement("div");
  const isActive = appState.getActiveSessionId() === session.id;
  row.className = `session-item ${isActive ? "active" : ""}`;

  const left = document.createElement("div");
  left.className = "session-item-left";

  if (leadingIconClass) {
    const icon = document.createElement("span");
    icon.className = `ui-icon ${leadingIconClass}`;
    icon.setAttribute("aria-hidden", "true");
    left.appendChild(icon);
  }

  const title = document.createElement("span");
  title.className = "session-title-text";
  title.title = session.title;
  title.textContent = session.title;
  left.appendChild(title);

  if (session.pinned) {
    const pinIcon = document.createElement("span");
    pinIcon.className = "ui-icon icon-sidebar-pin session-pin-indicator";
    pinIcon.title = "Pinned";
    pinIcon.setAttribute("aria-hidden", "true");
    left.appendChild(pinIcon);
  }

  const moreBtn = document.createElement("button");
  moreBtn.type = "button";
  moreBtn.className = "item-more-btn";
  moreBtn.title = "Options";
  moreBtn.setAttribute("aria-label", `Options for ${session.title}`);

  const moreIcon = document.createElement("span");
  moreIcon.className = "ui-icon icon-sidebar-more-vertical";
  moreIcon.setAttribute("aria-hidden", "true");
  moreBtn.appendChild(moreIcon);

  row.appendChild(left);
  row.appendChild(moreBtn);

  row.addEventListener("click", () => {
    appState.selectSession(session.id, session.workspace_dir);
    if (shouldAutoCloseSidebarDrawer()) {
      appState.setSidebarOpen(false);
      closeHoverOverlayImmediately();
    }
    renderSidebarSections();
  });

  moreBtn.addEventListener("click", (event) => {
    event.stopPropagation();
    showSessionContextMenu(event, session, availableProjects);
  });

  return row;
}

function createContextMenuItem(
  label: string,
  iconClass: string,
  isDanger: boolean,
  onClick: () => void,
): HTMLButtonElement {
  const btn = document.createElement("button");
  btn.type = "button";
  btn.className = `context-menu-item ${isDanger ? "danger" : ""}`;

  const icon = document.createElement("span");
  icon.className = `ui-icon ${iconClass}`;
  icon.setAttribute("aria-hidden", "true");

  const text = document.createElement("span");
  text.textContent = label;

  btn.appendChild(icon);
  btn.appendChild(text);
  btn.addEventListener("click", (event) => {
    event.stopPropagation();
    dismissContextMenu();
    onClick();
  });
  return btn;
}

/** Renders the Liquid Glass floating `...` context menu for a conversation item. */
function showSessionContextMenu(
  event: MouseEvent,
  session: SessionSummary,
  availableProjects: SidebarProjectGroup[],
): void {
  dismissContextMenu();
  closeSidebarPopovers();

  const trigger = event.currentTarget as HTMLElement;
  const rect = trigger.getBoundingClientRect();

  const menu = document.createElement("div");
  menu.className = "session-context-menu";
  menu.setAttribute("role", "menu");
  menu.style.top = `${Math.max(8, Math.min(window.innerHeight - 230, rect.bottom + 4))}px`;
  menu.style.left = `${Math.max(8, Math.min(window.innerWidth - 176, rect.left))}px`;

  menu.appendChild(
    createContextMenuItem("Share", "icon-sidebar-share", false, () => {
      if (navigator.clipboard?.writeText) {
        void navigator.clipboard.writeText(session.id).catch(() => {});
      }
    }),
  );

  menu.appendChild(
    createContextMenuItem("Rename", "icon-sidebar-pencil", false, () => {
      void showPromptDialog({
        title: "Rename Conversation",
        message: "Enter a new title for this conversation:",
        defaultValue: session.title,
        placeholder: "Conversation title",
        confirmText: "Rename",
        icon: "pencil",
      }).then(async (nextTitle) => {
        if (nextTitle && nextTitle.trim()) {
          await renameSessionIpc(session.id, nextTitle.trim());
          await refreshSidebarContent();
        }
      });
    }),
  );

  menu.appendChild(
    createContextMenuItem(session.pinned ? "Unpin" : "Pin", "icon-sidebar-pin", false, () => {
      void pinSessionIpc(session.id, !session.pinned).then(() => refreshSidebarContent());
    }),
  );

  if (session.mode === "work" && session.connector_id === null) {
    menu.appendChild(
      createContextMenuItem("Move to...", "icon-sidebar-folder-input", false, () => {
        const options = [
          { value: "", label: "[Standalone Chat]" },
          ...availableProjects.map((proj) => ({
            value: proj.workspace,
            label: proj.name,
            description: proj.workspace,
          })),
        ];
        void showSelectDialog({
          title: "Move Conversation",
          message: `Choose destination for "${session.title}":`,
          options,
          initialValue: session.workspace_dir ?? "",
          confirmText: "Move",
          icon: "folder",
        }).then(async (targetWorkspace) => {
          if (targetWorkspace === null) {
            return;
          }
          const normalized = targetWorkspace.trim() ? targetWorkspace.trim() : null;
          const updated = await moveSessionIpc(session.id, normalized);
          if (appState.getActiveSessionId() === session.id) {
            appState.selectSession(updated.id, updated.workspace_dir);
          }
          await refreshSidebarContent();
        });
      }),
    );
  }

  menu.appendChild(
    createContextMenuItem("Fork", "icon-sidebar-fork", false, () => {
      void forkSessionIpc(session.id).then(async (forked) => {
        appState.selectSession(forked.id, forked.workspace_dir);
        await refreshSidebarContent();
      });
    }),
  );

  const sep = document.createElement("div");
  sep.className = "context-menu-separator";
  menu.appendChild(sep);

  menu.appendChild(
    createContextMenuItem("Delete", "icon-sidebar-trash", true, () => {
      void showConfirmDialog({
        title: "Delete Conversation",
        message: `Are you sure you want to delete "${session.title}"? This action cannot be undone.`,
        confirmText: "Delete",
        cancelText: "Cancel",
        isDanger: true,
        icon: "trash",
      }).then(async (confirmed) => {
        if (!confirmed) {
          return;
        }
        await deleteSessionIpc(session.id);
        if (appState.getActiveSessionId() === session.id) {
          appState.selectSession(null, null);
        }
        await refreshSidebarContent();
      });
    }),
  );

  menu.addEventListener("click", (evt) => {
    evt.stopPropagation();
  });

  document.body.appendChild(menu);
  activeContextMenu = menu;
}

function renderProjectsSection(projects: SidebarProjectGroup[], mode: SessionMode): void {
  const section = document.getElementById("section-projects");
  const container = document.getElementById("projects-items-container");
  const badge = document.getElementById("projects-count-badge");
  if (!section || !container) {
    return;
  }

  section.hidden = mode !== "work";
  section.classList.toggle("collapsed", sidebarState.isProjectsCollapsed());
  if (badge) {
    badge.textContent = String(projects.length);
  }

  container.textContent = "";
  if (mode !== "work") {
    return;
  }

  if (projects.length === 0) {
    const empty = document.createElement("div");
    empty.className = "sidebar-empty-hint";
    empty.textContent = "No project sessions yet";
    container.appendChild(empty);
    return;
  }

  for (const project of projects) {
    const card = document.createElement("div");
    card.className = `project-card ${sidebarState.isProjectCollapsed(project.workspace) ? "collapsed" : ""}`;

    const header = document.createElement("div");
    const isProjectActive = appState.getActiveWorkspaceDir() === project.workspace;
    header.className = `project-header ${isProjectActive ? "active" : ""}`;

    const left = document.createElement("div");
    left.className = "session-item-left";

    const chevron = document.createElement("span");
    chevron.className = "ui-icon icon-sidebar-chevron-down chevron-icon proj-chevron";
    chevron.setAttribute("aria-hidden", "true");

    const folderIcon = document.createElement("span");
    folderIcon.className = "ui-icon icon-sidebar-folder";
    folderIcon.setAttribute("aria-hidden", "true");

    const title = document.createElement("span");
    title.className = "session-title-text";
    title.title = project.workspace;
    title.textContent = project.name;

    left.appendChild(chevron);
    left.appendChild(folderIcon);
    left.appendChild(title);

    const actions = document.createElement("div");
    actions.className = "project-header-actions";

    const newChatBtn = document.createElement("button");
    newChatBtn.type = "button";
    newChatBtn.className = "section-action-btn";
    newChatBtn.title = "New Conversation in Project";
    const newChatIcon = document.createElement("span");
    newChatIcon.className = "ui-icon icon-sidebar-new-chat";
    newChatIcon.setAttribute("aria-hidden", "true");
    newChatBtn.appendChild(newChatIcon);

    newChatBtn.addEventListener("click", (event) => {
      event.stopPropagation();
      void createSessionIpc("work", project.workspace)
        .then(async (created) => {
          appState.setActiveMode("work");
          appState.selectSession(created.id, created.workspace_dir);
          if (shouldAutoCloseSidebarDrawer()) {
            appState.setSidebarOpen(false);
            closeHoverOverlayImmediately();
          }
          await refreshSidebarContent();
        })
        .catch((err) => {
          console.warn("[LeftSidebar] Project new conversation failed:", err);
        });
    });

    actions.appendChild(newChatBtn);
    header.appendChild(left);
    header.appendChild(actions);

    header.addEventListener("click", () => {
      sidebarState.toggleProjectCollapsed(project.workspace);
    });

    card.appendChild(header);

    const list = document.createElement("div");
    list.className = "project-conversations";
    for (const session of project.sessions) {
      list.appendChild(createSessionRow(session, null, projects));
    }
    card.appendChild(list);
    container.appendChild(card);
  }
}

function renderSimpleSessionSection(
  sectionId: string,
  containerId: string,
  badgeId: string,
  sessions: SessionSummary[],
  isCollapsed: boolean,
  emptyLabel: string | null,
  leadingIconClass: string | null,
  availableProjects: SidebarProjectGroup[],
): void {
  const section = document.getElementById(sectionId);
  const container = document.getElementById(containerId);
  const badge = document.getElementById(badgeId);
  if (!section || !container) {
    return;
  }

  section.hidden = emptyLabel === null && sessions.length === 0;
  section.classList.toggle("collapsed", isCollapsed);
  if (badge) {
    badge.textContent = String(sessions.length);
  }

  container.textContent = "";
  if (sessions.length === 0 && emptyLabel) {
    const empty = document.createElement("div");
    empty.className = "sidebar-empty-hint";
    empty.textContent = emptyLabel;
    container.appendChild(empty);
    return;
  }

  for (const session of sessions) {
    container.appendChild(createSessionRow(session, leadingIconClass, availableProjects));
  }
}

/** Re-renders all visible Left Sidebar sections from `sidebarState` and `appState.activeMode`. */
export function renderSidebarSections(): void {
  const model = buildSidebarRenderModel(
    sidebarState.getSessions(),
    appState.getActiveMode(),
    sidebarState.getSearchQuery(),
  );

  const chatsTitle = document.getElementById("chats-section-title");
  if (chatsTitle) {
    chatsTitle.textContent = model.mode === "research" ? "Research" : "Chats";
  }

  renderProjectsSection(model.projects, model.mode);
  renderSimpleSessionSection(
    "section-chats",
    "chats-items-container",
    "chats-count-badge",
    model.chats,
    sidebarState.isChatsCollapsed(),
    model.mode === "research" ? "No research threads yet" : "No standalone chats",
    "icon-sidebar-chats",
    model.projects,
  );
  renderSimpleSessionSection(
    "section-connectors",
    "connectors-items-container",
    "connectors-count-badge",
    model.connectors,
    sidebarState.isConnectorsCollapsed(),
    null,
    "icon-sidebar-connectors",
    model.projects,
  );
}

function setupDesktopCompactHoverAndResize(host: HostKind): void {
  if (host !== "desktop") {
    return;
  }

  const viewport = document.getElementById("main-viewport");
  const sidebar = document.getElementById("left-sidebar");
  const brandContainer = document.getElementById("brand-container");

  const syncCompactBreakpoint = () => {
    const nextCompact = isCompactDesktopViewport();
    viewport?.classList.toggle("is-desktop-compact", nextCompact);

    if (nextCompact && !desktopCompactActive) {
      desktopCompactActive = true;
      closeHoverOverlayImmediately();
      if (appState.getSidebarOpen()) {
        desktopAutoCollapsed = true;
        appState.setSidebarOpen(false);
      }
    } else if (!nextCompact && desktopCompactActive) {
      desktopCompactActive = false;
      pointerInBrand = false;
      pointerInSidebar = false;
      closeHoverOverlayImmediately();
      viewport?.classList.remove("is-drawer-open");
      if (desktopAutoCollapsed && !appState.getSidebarOpen()) {
        desktopAutoCollapsed = false;
        appState.setSidebarOpen(true);
      }
    }
  };

  const scheduleHoverClose = () => {
    if (hoverCloseTimer !== undefined) {
      window.clearTimeout(hoverCloseTimer);
    }
    hoverCloseTimer = window.setTimeout(() => {
      hoverCloseTimer = undefined;
      if (
        !pointerInBrand &&
        !pointerInSidebar &&
        !modeDropdownOpen &&
        !profileDropupOpen &&
        !activeContextMenu
      ) {
        viewport?.classList.remove("is-desktop-hover-sidebar");
      }
    }, 180);
  };

  brandContainer?.addEventListener("mouseenter", () => {
    pointerInBrand = true;
    if (hoverCloseTimer !== undefined) {
      window.clearTimeout(hoverCloseTimer);
      hoverCloseTimer = undefined;
    }
    if (isCompactDesktopViewport() && !appState.getSidebarOpen()) {
      viewport?.classList.add("is-desktop-hover-sidebar");
    }
  });

  brandContainer?.addEventListener("mouseleave", () => {
    pointerInBrand = false;
    if (isCompactDesktopViewport()) {
      scheduleHoverClose();
    }
  });

  brandContainer?.addEventListener("click", () => {
    if (isCompactDesktopViewport()) {
      closeHoverOverlayImmediately();
    } else {
      desktopAutoCollapsed = false;
    }
  });

  sidebar?.addEventListener("mouseenter", () => {
    pointerInSidebar = true;
    if (hoverCloseTimer !== undefined) {
      window.clearTimeout(hoverCloseTimer);
      hoverCloseTimer = undefined;
    }
  });

  sidebar?.addEventListener("mouseleave", () => {
    pointerInSidebar = false;
    if (isCompactDesktopViewport() && !appState.getSidebarOpen()) {
      scheduleHoverClose();
    }
  });

  syncCompactBreakpoint();
  window.addEventListener("resize", syncCompactBreakpoint);
}

/**
 * Initializes the shared Left Sidebar across `desktop`, `mobile`, `vscode`, and `chrome`.
 */
export function initLeftSidebar(host: HostKind): void {
  setupModeDropdown();
  setupTopActions();
  setupSearch();
  setupSectionCollapseToggles();
  setupProfileFooter();
  setupDrawerTriggers(host);
  setupDesktopResizeHandle(host);
  setupDesktopCompactHoverAndResize(host);

  syncSidebarWithAppState(appState.getSnapshot(), host);
  renderSidebarSections();

  appState.subscribe((snapshot) => {
    syncSidebarWithAppState(snapshot, host);
    renderSidebarSections();
  });

  sidebarState.subscribe(() => {
    renderSidebarSections();
  });

  window.addEventListener("click", () => {
    dismissContextMenu();
    closeSidebarPopovers();
    if (isCompactDesktopViewport() && !pointerInBrand && !pointerInSidebar) {
      closeHoverOverlayImmediately();
    }
  });

  window.addEventListener("resize", () => {
    dismissContextMenu();
  });

  window.addEventListener("keydown", (event: KeyboardEvent) => {
    if (event.key !== "Escape") {
      return;
    }
    dismissContextMenu();
    closeSidebarPopovers();
    closeHoverOverlayImmediately();
    if (shouldAutoCloseSidebarDrawer() && appState.getSidebarOpen()) {
      appState.setSidebarOpen(false);
    }
  });

  // Auto-refresh whenever the Rust watcher or mockTransport emits `storage.changed`.
  getRpc().onNotification("storage.changed", () => {
    void refreshSidebarContent();
  });

  void refreshSidebarContent();
}
