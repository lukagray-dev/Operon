/**
 * Mobile System Navigation Controller (`apps/ui/src/ts/shared/mobileNav.ts`).
 *
 * Bridges Android's system back button / predictive back gesture (`MainActivity.kt`)
 * into Operon's layered UI state so pressing Back steps cleanly through:
 * 1. Open modal dialogs (`.dialog-overlay`)
 * 2. Floating popovers & context menus
 * 3. Settings drill-down subviews -> Mobile `categories` index -> close Settings
 * 4. Right sidebar / Summary overview / Library / Automation panels
 * 5. Left sidebar drawer
 * 6. Active session -> returns `false` only at root so the OS exits/backgrounds the app.
 */

import { dismissContextMenu } from "../left-sidebar/sidebar.js";
import { dismissInputPopovers } from "../main-content/input/menu.js";
import { dismissTopbarMenus } from "../main-content/topbar/menu.js";
import { handleSettingsMobileBack } from "../settings/settings.js";
import { appState, type AppStateSnapshot } from "./state.js";
import type { HostKind } from "./types.js";

/** Ordered layers handled by mobile system back navigation. */
export type MobileBackResolution =
  | "dialog"
  | "popover"
  | "remote_page"
  | "settings"
  | "right_sidebar"
  | "overview"
  | "library"
  | "left_sidebar"
  | "exit";

/** Pure decision helper resolving the highest-priority layer to dismiss on Back. */
export function resolveMobileBackAction(opts: {
  hasDialog: boolean;
  hasPopover: boolean;
  snapshot: AppStateSnapshot;
}): MobileBackResolution {
  if (opts.hasDialog) {
    return "dialog";
  }
  if (opts.hasPopover) {
    return "popover";
  }
  if (opts.snapshot.remotePageOpen) {
    return "remote_page";
  }
  if (opts.snapshot.settingsOpen) {
    return "settings";
  }
  if (opts.snapshot.rightSidebarOpen) {
    return "right_sidebar";
  }
  if (opts.snapshot.overviewOpen) {
    return "overview";
  }
  if (opts.snapshot.libraryOpen) {
    return "library";
  }
  if (opts.snapshot.sidebarOpen) {
    return "left_sidebar";
  }
  return "exit";
}

function hasOpenPopover(): boolean {
  if (typeof document === "undefined") {
    return false;
  }
  return Boolean(
    document.querySelector(
      ".input-popover, .topbar-more-menu, .topbar-submenu, .session-context-menu, #sidebar-mode-dropdown.open, #sidebar-profile-dropup.open",
    ),
  );
}

function closeOpenPopovers(): void {
  dismissInputPopovers();
  dismissTopbarMenus();
  dismissContextMenu();
  const modeDropdown = document.getElementById("sidebar-mode-dropdown");
  const modeBtn = document.getElementById("btn-sidebar-mode");
  modeDropdown?.classList.remove("open");
  modeBtn?.classList.remove("active");
  modeBtn?.setAttribute("aria-expanded", "false");

  const profileDropup = document.getElementById("sidebar-profile-dropup");
  const profileBtn = document.getElementById("btn-sidebar-profile");
  profileDropup?.classList.remove("open");
  profileBtn?.classList.remove("active");
  profileBtn?.setAttribute("aria-expanded", "false");
}

/**
 * Executes one step of mobile system back navigation.
 * Returns `true` if the back press was consumed internally, or `false` when
 * the app is already at the root screen so Android can handle system exit.
 */
export function handleMobileSystemBack(): boolean {
  if (typeof document === "undefined") {
    return false;
  }

  const nativeDialog = document.querySelector<HTMLDialogElement>("dialog[open]");
  if (nativeDialog) {
    // Match native Escape semantics so a form may keep its dialog open while saving.
    if (nativeDialog.dispatchEvent(new Event("cancel", { cancelable: true }))) nativeDialog.close();
    return true;
  }

  const hasDialog = Boolean(document.querySelector(".dialog-overlay"));
  const action = resolveMobileBackAction({
    hasDialog,
    hasPopover: hasOpenPopover(),
    snapshot: appState.getSnapshot(),
  });

  switch (action) {
    case "dialog":
      window.dispatchEvent(new KeyboardEvent("keydown", { key: "Escape", bubbles: true }));
      return true;
    case "popover":
      closeOpenPopovers();
      return true;
    case "remote_page":
      appState.setRemotePageOpen(false);
      return true;
    case "settings":
      if (handleSettingsMobileBack()) {
        return true;
      }
      appState.setSettingsOpen(false);
      return true;
    case "right_sidebar":
      appState.setRightSidebarOpen(false);
      return true;
    case "overview":
      appState.setOverviewOpen(false);
      return true;
    case "library":
      appState.toggleLibrary();
      return true;
    case "left_sidebar":
      appState.setSidebarOpen(false);
      return true;
    case "exit":
      return false;
  }
}

/** Registers `window.__operonHandleMobileBack` when running on `mobile`. */
export function initMobileNavigation(host: HostKind): void {
  if (host !== "mobile" || typeof window === "undefined") {
    return;
  }

  const win = window as unknown as {
    __operonHandleMobileBack?: () => boolean;
  };
  win.__operonHandleMobileBack = handleMobileSystemBack;
}
