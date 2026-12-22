/**
 * Titlebar application menus (`File`, `View`, `Mode`, `Window`, `Help`).
 *
 * Manages menu open/close state, hover-switching while a menu is open,
 * `Escape` / outside-click dismissal, checkmark synchronization for toggleable
 * `View` panels and active `Mode` (`Work` / `Research`), and IPC/state actions.
 */

import { refreshSidebarContent } from "../left-sidebar/sidebar.js";
import { openBrowser } from "../right-sidebar/main-content/browser/browser.js";
import { mapTargetToTabKind, rightSidebarState } from "../right-sidebar/state.js";
import { pickDirectoryWithFallback } from "../shared/directoryPicker.js";
import { openHostLink } from "../shared/links.js";
import { appState, type AppStateSnapshot, type TitlebarMenuId } from "../shared/state.js";
import {
  closeWindowIpc,
  createNewSessionIpc,
  exitApplicationIpc,
} from "./ipc.js";
import { runManualUpdateCheck } from "./updater-ui.js";

const DOCUMENTATION_URL = "https://github.com/lukagray-dev/Operon/tree/main/docs";
const REPORT_BUG_URL = "https://github.com/lukagray-dev/Operon/issues";
const FOLLOW_CREATOR_URL = "https://www.instagram.com/lukagray.official/";
const REPOSITORY_URL = "https://github.com/lukagray-dev/Operon";

const VALID_MENUS: ReadonlySet<string> = new Set(["file", "view", "mode", "window", "help"]);

/** Pure helper returning the next active menu after clicking a trigger. */
export function resolveMenuTriggerClick(
  currentMenu: TitlebarMenuId | null,
  clickedMenu: string | undefined,
): TitlebarMenuId | null {
  if (!clickedMenu || !VALID_MENUS.has(clickedMenu)) {
    return null;
  }
  const typed = clickedMenu as TitlebarMenuId;
  return currentMenu === typed ? null : typed;
}

/** Pure helper returning the next active menu when hovering a trigger while a menu is open. */
export function resolveMenuTriggerHover(
  currentMenu: TitlebarMenuId | null,
  hoveredMenu: string | undefined,
): TitlebarMenuId | null {
  if (!currentMenu || !hoveredMenu || !VALID_MENUS.has(hoveredMenu)) {
    return currentMenu;
  }
  return hoveredMenu as TitlebarMenuId;
}

/** Updates `.is-checked` and `aria-checked` attributes on a checkable menu item. */
function setMenuItemChecked(elementId: string, checked: boolean): void {
  const el = document.getElementById(elementId);
  if (!el) {
    return;
  }
  el.classList.toggle("is-checked", checked);
  el.setAttribute("aria-checked", String(checked));
}

/** Synchronizes open menu visibility and all `View` / `Mode` checkmarks with `appState`. */
function syncMenuDomWithState(
  snapshot: AppStateSnapshot,
  menuTriggers: NodeListOf<HTMLButtonElement>,
  dropdownMenus: NodeListOf<HTMLElement>,
): void {
  for (const btn of menuTriggers) {
    const isActive = btn.dataset.menu === snapshot.activeMenu;
    btn.classList.toggle("active", isActive);
    btn.setAttribute("aria-expanded", String(isActive));
  }

  for (const menu of dropdownMenus) {
    menu.classList.toggle("open", menu.dataset.menu === snapshot.activeMenu);
  }

  // View menu checkmarks (reflect current open state of each panel).
  setMenuItemChecked("menu-item-view-left-sidebar", snapshot.sidebarOpen);
  setMenuItemChecked("menu-item-view-right-sidebar", snapshot.rightSidebarOpen);
  for (const tab of ["review", "terminal", "files", "browser"] as const) {
    setMenuItemChecked(
      "menu-item-view-" + tab,
      snapshot.rightSidebarOpen &&
        rightSidebarState.getActiveTab()?.kind === mapTargetToTabKind(tab),
    );
  }

  // Mode menu radio checkmarks (Work vs Research).
  setMenuItemChecked("menu-item-mode-work", snapshot.activeMode === "work");
  setMenuItemChecked("menu-item-mode-research", snapshot.activeMode === "research");
}

/** Initializes all titlebar dropdown menus and binds their actions. */
export function setupMenus(): void {
  const menuTriggers = document.querySelectorAll<HTMLButtonElement>(".menu-trigger");
  const dropdownMenus = document.querySelectorAll<HTMLElement>(".dropdown-menu");

  for (const trigger of menuTriggers) {
    trigger.addEventListener("click", (event) => {
      event.stopPropagation();
      const next = resolveMenuTriggerClick(appState.getActiveMenu(), trigger.dataset.menu);
      appState.setActiveMenu(next);
    });

    trigger.addEventListener("mouseenter", () => {
      const next = resolveMenuTriggerHover(appState.getActiveMenu(), trigger.dataset.menu);
      appState.setActiveMenu(next);
    });
  }

  // Prevent clicks inside an open dropdown surface from bubbling to `window` before item click runs.
  for (const menu of dropdownMenus) {
    menu.addEventListener("click", (event) => {
      event.stopPropagation();
    });
  }

  syncMenuDomWithState(appState.getSnapshot(), menuTriggers, dropdownMenus);
  appState.subscribe((snapshot) => {
    syncMenuDomWithState(snapshot, menuTriggers, dropdownMenus);
  });

  rightSidebarState.subscribe(() => {
    syncMenuDomWithState(appState.getSnapshot(), menuTriggers, dropdownMenus);
  });

  window.addEventListener("click", () => {
    if (appState.getActiveMenu() !== null) {
      appState.setActiveMenu(null);
    }
  });

  window.addEventListener("keydown", (event: KeyboardEvent) => {
    if (event.key === "Escape" && appState.getActiveMenu() !== null) {
      event.preventDefault();
      appState.setActiveMenu(null);
    }
  });

  setupFileMenuActions();
  setupViewMenuActions();
  setupModeMenuActions();
  setupWindowMenuActions();
  setupHelpMenuActions();
}

function bindMenuAction(elementId: string, handler: () => void | Promise<void>): void {
  document.getElementById(elementId)?.addEventListener("click", () => {
    appState.setActiveMenu(null);
    void Promise.resolve(handler()).catch((err) => {
      console.warn(`[Titlebar:Menu] Action "${elementId}" failed:`, err);
    });
  });
}

function setupFileMenuActions(): void {
  bindMenuAction("menu-item-new-chat", async () => {
    // Top-level File -> New Conversation always creates a non-project chat (`workspaceDir: null`).
    const session = await createNewSessionIpc(appState.getActiveMode(), null);
    appState.selectSession(session.id, session.workspace_dir);
    await refreshSidebarContent();
    (document.getElementById("prompt-textarea") as HTMLTextAreaElement | null)?.focus();
  });

  bindMenuAction("menu-item-open-project", async () => {
    const selectedPath = await pickDirectoryWithFallback({
      title: "Open Project Folder",
    });
    if (!selectedPath || !selectedPath.trim()) {
      return;
    }
    appState.setActiveMode("work");
    const session = await createNewSessionIpc("work", selectedPath.trim());
    appState.selectSession(session.id, session.workspace_dir);
    await refreshSidebarContent();
  });

  bindMenuAction("menu-item-settings", () => {
    appState.openSettings();
  });
}

function setupViewMenuActions(): void {
  bindMenuAction("menu-item-view-left-sidebar", () => {
    appState.toggleSidebar();
  });

  bindMenuAction("menu-item-view-right-sidebar", () => {
    appState.toggleRightSidebar();
  });

  // Use the same panel routing as the Summary actions.
  for (const tab of ["review", "terminal", "files", "browser"] as const) {
    bindMenuAction("menu-item-view-" + tab, () => {
      const kind = mapTargetToTabKind(tab);
      if (tab === "browser" && !rightSidebarState.getTabs().some((entry) => entry.kind === kind)) {
        openBrowser();
      } else {
        rightSidebarState.openTab({ kind });
        appState.openSummaryTarget(tab);
      }
    });
  }
}

function setupModeMenuActions(): void {
  bindMenuAction("menu-item-mode-work", () => {
    appState.setActiveMode("work");
  });

  bindMenuAction("menu-item-mode-research", () => {
    appState.setActiveMode("research");
  });
}

function setupWindowMenuActions(): void {
  bindMenuAction("menu-item-close-window", () => closeWindowIpc());
  bindMenuAction("menu-item-exit", () => exitApplicationIpc());
}

function setupHelpMenuActions(): void {
  bindMenuAction("menu-item-documentation", () => {
    void openHostLink(DOCUMENTATION_URL);
  });
  bindMenuAction("menu-item-check-update", () => {
    void runManualUpdateCheck();
  });
  bindMenuAction("menu-item-report-bug", () => {
    void openHostLink(REPORT_BUG_URL);
  });
  bindMenuAction("menu-item-about", () => {
    appState.openSettings("about");
  });
  bindMenuAction("menu-item-follow-creator", () => {
    void openHostLink(FOLLOW_CREATOR_URL);
  });
  bindMenuAction("menu-item-see-repo", () => {
    void openHostLink(REPOSITORY_URL);
  });
}
