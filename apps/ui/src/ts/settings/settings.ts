/**
 * Root Settings Coordinator (`apps/ui/src/ts/settings/settings.ts`).
 *
 * Mounts `#settings-overlay` inside the single shared `apps/ui/src/index.html`
 * bundle and adapts across all 4 surfaces:
 * - `desktop`: Centered Liquid Glass modal covering 85% of the viewport.
 * - `mobile`: Full-viewport page overlay with 2-step drill-down (`Categories` -> `Detail`).
 * - `vscode` / `chrome`: Opens in an editor/browser tab (`shell.open_settings`)
 *   when hosted inside VS Code / Chrome (`view="workspace"` -> `"settings"`),
 *   or falls back to the in-page modal during standalone `?mock=1` previews.
 */

import { showActionDialog } from "../shared/dialog.js";
import { getRpc } from "../shared/rpc.js";
import { appState, applyUiPreferencesToDocument } from "../shared/state.js";
import type {
  AppViewKind,
  HostKind,
  SettingsBundle,
  SettingsTabId,
  StorageChangedNotification,
} from "../shared/types.js";
import { getSettingsBundleIpc, openSettingsHostTabIpc } from "./ipc.js";
import { SETTINGS_CATEGORIES } from "./left-sidebar/categories.js";
import { mountSettingsSidebar } from "./left-sidebar/sidebar.js";
import { renderAboutPanel } from "./main-content/about/about.js";
import { renderBrowserPanel } from "./main-content/browser/browser.js";
import {
  cleanupAppearanceOrbs,
  renderAppearancePanel,
  waitForAppearanceSaves,
} from "./main-content/appearance/appearance.js";
import {
  isConnectorsSubViewOpen,
  renderConnectorsPanel,
  resetConnectorsSubView,
} from "./main-content/connectors/connectors.js";
import { renderCronPanel } from "./main-content/cron/cron.js";
import { renderGeneralPanel } from "./main-content/general/general.js";
import { refreshMemoryPanelData, renderMemoryPanel } from "./main-content/memory/memory.js";
import {
  isModelsSubViewOpen,
  renderModelsPanel,
  resetModelsSubView,
} from "./main-content/models/models.js";
import { renderPermissionsPanel } from "./main-content/permissions/permissions.js";
import { settingsState } from "./state.js";

let initialized = false;
let tabRoutingInFlight = false;
let mobileBackHandler: (() => boolean) | null = null;

/**
 * Handles Android/Mobile system back navigation while Settings is open:
 * - Drill-down subview (`models` provider / `connectors` server) -> back to tab root
 * - Mobile detail page -> back to `categories` index
 * - Mobile `categories` index -> closes Settings back to main view
 */
export function handleSettingsMobileBack(): boolean {
  return mobileBackHandler ? mobileBackHandler() : false;
}

function applyBootBundleToAppState(bundle: SettingsBundle): void {
  applyUiPreferencesToDocument(bundle.app.ui);
  appState.setUiPreferences(bundle.app.ui);
  appState.setBrowserPreferences(bundle.app.browser);
  appState.setAutoApprove(bundle.app.behavior.global_auto_approve_default);
  appState.setBehaviorPreferences({
    globalAutoApproveDefault: bundle.app.behavior.global_auto_approve_default,
    autoScrollStream: bundle.app.behavior.auto_scroll_stream,
    autoCollapseReasoningTools: bundle.app.behavior.auto_collapse_reasoning_tools,
    notifyOnPermissionRequest: bundle.app.behavior.notify_on_permission_request,
    notifyOnResponseComplete: bundle.app.behavior.notify_on_response_complete,
    autoUpdateChecks: bundle.app.behavior.auto_update_checks,
    compactionThresholdRatio: bundle.app.behavior.compaction_threshold_ratio ?? 0.95,
  });
  if (bundle.profile_redacted.google_account) {
    appState.setAuthAccount(bundle.profile_redacted.google_account);
  }
}

function getCategoryLabel(tab: SettingsTabId): string {
  return SETTINGS_CATEGORIES.find((c) => c.id === tab)?.label ?? "Settings";
}

function renderActiveCategoryPanel(
  hostEl: HTMLElement,
  tab: SettingsTabId,
  bundle: SettingsBundle,
  host: HostKind,
): void {
  if (tab !== "appearance") {
    cleanupAppearanceOrbs();
  }
  if (tab !== "models") {
    resetModelsSubView();
  }
  if (tab !== "connectors") {
    resetConnectorsSubView();
  }

  switch (tab) {
    case "general":
      renderGeneralPanel(hostEl, bundle, host);
      return;
    case "appearance":
      renderAppearancePanel(hostEl, bundle, host);
      return;
    case "models":
      renderModelsPanel(hostEl, bundle, host);
      return;
    case "permissions":
      renderPermissionsPanel(hostEl, bundle, host);
      return;
    case "browser":
      renderBrowserPanel(hostEl, bundle, host);
      return;
    case "connectors":
      renderConnectorsPanel(hostEl, bundle, host);
      return;
    case "memory":
      renderMemoryPanel(hostEl, bundle, host);
      return;
    case "about":
      renderAboutPanel(hostEl, bundle, host);
      return;
  }
}

/**
 * Initializes the cross-surface Settings module, hydrates initial preferences
 * (`settings.get`), and binds `appState.settingsOpen`, `Ctrl+,`, and `Escape`.
 */
export function initSettings(host: HostKind, viewKind: AppViewKind): void {
  if (initialized) {
    return;
  }
  initialized = true;

  settingsState.setHostKind(host);
  settingsState.setActiveTab(appState.getActiveSettingsTab());

  const overlay = document.getElementById("settings-overlay");
  if (!overlay) {
    return;
  }

  overlay.replaceChildren();

  const shell = document.createElement("div");
  shell.className = "settings-modal-shell";
  shell.setAttribute("role", "dialog");
  shell.setAttribute("aria-modal", viewKind === "workspace" ? "true" : "false");
  shell.setAttribute("aria-label", "Operon Settings");

  const sidebarEl = document.createElement("aside");
  sidebarEl.id = "settings-sidebar";
  sidebarEl.className = "settings-sidebar";

  const contentArea = document.createElement("section");
  contentArea.className = "settings-content-area";

  // Top bar inside Settings Content Area:
  // - On Mobile detail view: `< Back` + category title + `×` Close
  // - On Desktop / standalone fallback: right-aligned `×` Close button (hidden in standalone VS Code/Chrome tabs)
  const contentHeader = document.createElement("div");
  contentHeader.className = "settings-content-topbar";

  const mobileBackBtn = document.createElement("button");
  mobileBackBtn.type = "button";
  mobileBackBtn.className = "settings-mobile-back-btn";
  const backIcon = document.createElement("span");
  backIcon.className = "ui-icon icon-settings-chevron-left";
  backIcon.setAttribute("aria-hidden", "true");
  const backText = document.createElement("span");
  backText.textContent = "Settings";
  mobileBackBtn.appendChild(backIcon);
  mobileBackBtn.appendChild(backText);
  mobileBackBtn.addEventListener("click", () => {
    cleanupAppearanceOrbs();
    settingsState.setMobileView("categories");
  });

  const mobileDetailTitle = document.createElement("span");
  mobileDetailTitle.className = "settings-mobile-detail-title";
  mobileDetailTitle.textContent = getCategoryLabel(settingsState.getActiveTab());

  const desktopCloseBtn = document.createElement("button");
  desktopCloseBtn.id = "btn-settings-close";
  desktopCloseBtn.type = "button";
  desktopCloseBtn.className = "settings-close-btn";
  desktopCloseBtn.title = "Close Settings (Esc)";
  desktopCloseBtn.setAttribute("aria-label", "Close Settings");
  const closeIcon = document.createElement("span");
  closeIcon.className = "ui-icon icon-settings-close";
  closeIcon.setAttribute("aria-hidden", "true");
  desktopCloseBtn.appendChild(closeIcon);
  desktopCloseBtn.addEventListener("click", () => {
    appState.setSettingsOpen(false);
  });

  contentHeader.appendChild(mobileBackBtn);
  contentHeader.appendChild(mobileDetailTitle);
  contentHeader.appendChild(desktopCloseBtn);

  const panelHost = document.createElement("div");
  panelHost.id = "settings-panel-host";
  panelHost.className = "settings-content-viewport";

  contentArea.appendChild(contentHeader);
  contentArea.appendChild(panelHost);

  shell.appendChild(sidebarEl);
  shell.appendChild(contentArea);
  overlay.appendChild(shell);

  mountSettingsSidebar(sidebarEl, host);

  const isHostTabSurface = (host === "vscode" || host === "chrome") && viewKind === "workspace";
  const isChromeExtension = host === "chrome" && location.protocol === "chrome-extension:";

  const isModalVisible = (): boolean => {
    if (viewKind === "settings") {
      return true;
    }
    if (isChromeExtension || (isHostTabSurface && tabRoutingInFlight)) {
      return false;
    }
    return appState.getSettingsOpen();
  };

  const syncShellVisibility = () => {
    const isOpen = isModalVisible();
    overlay.hidden = !isOpen;
    overlay.classList.toggle("is-open", isOpen);

    const mobileView = settingsState.getMobileView();
    shell.dataset.mobileView = mobileView;
    mobileDetailTitle.textContent = getCategoryLabel(settingsState.getActiveTab());

    if (!isOpen) {
      cleanupAppearanceOrbs();
    }
  };

  let unmountSchedule: (() => void) | undefined;
  let lastRenderedKey = "";
  let lastRenderedBundle: SettingsBundle | null = null;

  const renderIfVisible = (force = false) => {
    syncShellVisibility();
    const isOpen = isModalVisible();
    if (!isOpen) {
      unmountSchedule?.();
      unmountSchedule = undefined;
      lastRenderedKey = "";
      lastRenderedBundle = null;
      return;
    }

    const snap = settingsState.getSnapshot();
    if (snap.activeTab === "schedule") {
      if (!unmountSchedule) {
        cleanupAppearanceOrbs();
        resetModelsSubView();
        resetConnectorsSubView();
        unmountSchedule = renderCronPanel(panelHost, host === "desktop");
      }
      lastRenderedKey = "";
      return;
    }
    unmountSchedule?.();
    unmountSchedule = undefined;
    if (!snap.bundle) {
      panelHost.replaceChildren();
      const loading = document.createElement("div");
      loading.className = "settings-loading-state";
      loading.textContent = "Loading settings...";
      panelHost.appendChild(loading);
      return;
    }

    const key = `${snap.activeTab}:${snap.mobileView}`;
    if (force || key !== lastRenderedKey || snap.bundle !== lastRenderedBundle) {
      lastRenderedKey = key;
      lastRenderedBundle = snap.bundle;
      renderActiveCategoryPanel(panelHost, snap.activeTab, snap.bundle, host);
    }
  };

  const refreshBundle = async (forceRerender = false) => {
    settingsState.setLoading(true);
    try {
      await waitForAppearanceSaves();
      const bundle = await getSettingsBundleIpc();
      settingsState.setBundle(bundle);
      applyBootBundleToAppState(bundle);
      renderIfVisible(forceRerender);
    } catch (err) {
      console.warn("[Settings] settings.get failed:", err);
    } finally {
      settingsState.setLoading(false);
    }
  };

  // Load initial settings immediately at boot so bundled fonts & defaults apply everywhere.
  void refreshBundle(true);

  mobileBackHandler = () => {
    if (viewKind !== "workspace" || !appState.getSettingsOpen()) {
      return false;
    }
    const activeTab = settingsState.getActiveTab();
    if (activeTab === "models" && isModelsSubViewOpen()) {
      resetModelsSubView();
      renderIfVisible(true);
      return true;
    }
    if (activeTab === "connectors" && isConnectorsSubViewOpen()) {
      resetConnectorsSubView();
      renderIfVisible(true);
      return true;
    }
    if (settingsState.getMobileView() === "detail") {
      cleanupAppearanceOrbs();
      settingsState.setMobileView("categories");
      return true;
    }
    appState.setSettingsOpen(false);
    return true;
  };

  let prevOpen = appState.getSettingsOpen();
  appState.subscribe((snap) => {
    const justOpened = snap.settingsOpen && !prevOpen;
    prevOpen = snap.settingsOpen;

    if (justOpened) {
      // VS Code & Chrome sidebars delegate Settings to a full editor/browser tab.
      if (isHostTabSurface) {
        if (tabRoutingInFlight) return;
        tabRoutingInFlight = true;
        void openSettingsHostTabIpc(snap.activeSettingsTab)
          .then((res) => {
            if (res.opened_in_tab) {
              appState.setSettingsOpen(false);
            } else if (isChromeExtension) {
              throw new Error("Chrome did not open the Settings tab.");
            } else {
              // Standalone browser `?mock=1` preview fallback: open in-page modal.
              if (snap.activeSettingsTab !== settingsState.getActiveTab()) {
                settingsState.setActiveTab(snap.activeSettingsTab);
              }
              void refreshBundle(true);
            }
          })
          .catch((err) => {
            if (isChromeExtension) {
              appState.setSettingsOpen(false);
              void showActionDialog({
                title: "Couldn't open Settings",
                message: err instanceof Error ? err.message : String(err),
                options: [],
              });
              return;
            }
            if (snap.activeSettingsTab !== settingsState.getActiveTab()) {
              settingsState.setActiveTab(snap.activeSettingsTab);
            }
            void refreshBundle(true);
          })
          .finally(() => {
            tabRoutingInFlight = false;
            renderIfVisible(false);
          });
        return;
      }

      if (snap.activeSettingsTab !== settingsState.getActiveTab()) {
        settingsState.setActiveTab(snap.activeSettingsTab);
      }

      if (host === "mobile") {
        settingsState.setMobileView("categories");
      }
      void refreshBundle(true);
      return;
    }

    if (snap.activeSettingsTab !== settingsState.getActiveTab()) {
      settingsState.setActiveTab(snap.activeSettingsTab);
    }

    renderIfVisible(false);
  });

  settingsState.subscribe(() => {
    renderIfVisible(false);
  });

  // Backdrop click on Desktop closes the 85% modal
  overlay.addEventListener("click", (event) => {
    if (viewKind === "workspace" && event.target === overlay) {
      appState.setSettingsOpen(false);
    }
  });

  // Global shortcuts: `Ctrl+,` toggles Settings; `Escape` closes when no modal dialog is stacked above
  window.addEventListener("keydown", (event: KeyboardEvent) => {
    if ((event.ctrlKey || event.metaKey) && event.key === ",") {
      if (viewKind === "workspace") {
        event.preventDefault();
        appState.toggleSettings();
      }
      return;
    }

    if (event.key === "Escape" && viewKind === "workspace" && appState.getSettingsOpen()) {
      if (document.querySelector(".dialog-overlay, dialog[open]")) {
        return;
      }
      event.preventDefault();
      appState.setSettingsOpen(false);
    }
  });

  // Real-time refresh when another surface (Desktop / VS Code / Chrome) writes `~/.operon/`
  getRpc().onNotification<StorageChangedNotification>("storage.changed", (notif) => {
    if (notif.scopes.includes("config")) {
      void refreshBundle(appState.getSettingsOpen() || viewKind === "settings");
    }
    if (
      notif.scopes.includes("memory") &&
      (appState.getSettingsOpen() || viewKind === "settings") &&
      settingsState.getActiveTab() === "memory"
    ) {
      void refreshMemoryPanelData(panelHost);
    }
  });

  syncShellVisibility();
}
