/**
 * Dedicated Remote Control Page & Full AnyDesk Mirroring Controller
 * (`apps/ui/src/ts/remote/cockpit.ts`).
 *
 * Responsibilities:
 * - On **Mobile**:
 *   - Drives the full-screen `#remote-page-view` opened from the sidebar `Remote` button
 *     (directly below `Connectors`), listing live `Online`/`Offline` Desktop, VS Code,
 *     and Chrome hosts with auto-refresh every 12s while open.
 *   - On successful P2P connect: closes the Remote page, jumps straight to the host's
 *     exact screen (`remote.ui_snapshot`), reveals `Work` in the sidebar, and enables
 *     full bidirectional mirroring (`Work`, `Research`, `Settings`, sessions, drawers).
 *   - Shows `#remote-status-bar` banner + crisp green border outline around `#app`.
 * - On **Desktop / VS Code / Chrome**:
 *   - Listens for `remote.host_connection_changed` to toggle the green border outline
 *     denoting that the host is actively controlled by Mobile.
 *   - Pushes `remote.ui_sync` (`origin: "host"`) on local navigation and applies
 *     incoming client `remote.ui_sync` updates without echo loops.
 */

import { refreshSidebarContent } from "../left-sidebar/sidebar.js";
import {
  applyRemoteDraftText,
  applyRemoteInputPopover,
  registerRemoteInputEmitter,
} from "../main-content/input/input.js";
import { browserTab } from "../right-sidebar/main-content/browser/browser.js";
import {
  applyRemoteBrowserFrame,
  type RemoteBrowserFramePayload,
} from "../right-sidebar/main-content/browser/remotePreview.js";
import { reviewState } from "../right-sidebar/main-content/review/state.js";
import { mapTargetToTabKind, rightSidebarState } from "../right-sidebar/state.js";
import { formatRpcErrorMessage } from "../shared/authError.js";
import { getRpc } from "../shared/rpc.js";
import {
  appState,
  type AppStateSnapshot,
  type RightSidebarTabId,
  type SelectedModelConfig,
} from "../shared/state.js";
import type {
  HostKind,
  RemoteDeviceInfo,
  RemoteDisconnectedNotification,
  RemoteHostConnectionNotification,
  RemoteLiveEvent,
  RemoteUiState,
  SessionMode,
  SettingsTabId,
} from "../shared/types.js";
import {
  connectRemoteDeviceIpc,
  disconnectRemoteDeviceIpc,
  getRemoteStatusIpc,
  listRemoteDevicesIpc,
  requestRemoteUiSnapshotIpc,
  sendRemoteLiveEventIpc,
  sendRemoteUiSyncIpc,
  signInRemoteGoogleIpc,
} from "./ipc.js";
import { buildRemoteCockpitDisplayModel, isRemoteBorderActive } from "./state.js";

const DEVICE_POLL_INTERVAL_MS = 12_000;

let isLoadingDevices = false;
let connectingPeerKey: string | null = null;
let cockpitError = "";
let pollTimer: number | undefined;
let applyingDepth = 0;
let uiSyncTimer: number | undefined;
let uiSyncSeq = 0;
let lastAppliedSeq = 0;
let lastEmittedUiKey = "";
let userInitiatedDisconnect = false;
let lastConnectedPeerKey: string | null = null;
let reconnectAttempt = 0;
let reconnectTimer: number | undefined;
let scrollMirrorTimer: number | undefined;
let suppressScrollEmitUntil = 0;

const MAX_RECONNECT_ATTEMPTS = 3;

function clearReconnectTimer(): void {
  if (reconnectTimer !== undefined) {
    window.clearTimeout(reconnectTimer);
    reconnectTimer = undefined;
  }
}

function hostLabel(host: HostKind): string {
  if (host === "vscode") return "VS Code";
  if (host === "chrome") return "Chrome";
  if (host === "mobile") return "Mobile";
  return "Desktop";
}

function hostIconClass(host: HostKind): string {
  if (host === "vscode") return "icon-remote-vscode";
  if (host === "chrome") return "icon-remote-chrome";
  return "icon-remote-desktop";
}

function snapshotToUiState(snap: AppStateSnapshot, origin: "host" | "client"): RemoteUiState {
  const tabs = rightSidebarState.getTabs();
  const activeTabId = rightSidebarState.getActiveTabId();
  const activeTab = activeTabId ? tabs.find((t) => t.id === activeTabId) : null;
  const activeBrowserUrl =
    activeTab?.kind === "browser" ? (browserTab(activeTab.id).page?.url ?? null) : null;
  return {
    active_mode: snap.activeMode,
    active_session_id: snap.activeSessionId,
    workspace_dir: snap.activeWorkspaceDir,
    active_branch_name: snap.activeBranchName,
    settings_open: snap.settingsOpen,
    active_settings_tab: snap.activeSettingsTab,
    overview_open: snap.overviewOpen,
    right_sidebar_open: snap.rightSidebarOpen,
    right_sidebar_tab: snap.rightSidebarTab,
    right_sidebar_tabs: tabs.map((t) => ({
      id: t.id,
      kind: t.kind,
      title: t.title,
      file_path: t.filePath ?? null,
      url: t.kind === "browser" ? (browserTab(t.id).page?.url ?? null) : null,
    })),
    right_sidebar_active_tab_id: activeTabId,
    review_scope: reviewState.getScope(),
    review_selected_file: null,
    remote_browser_url: activeBrowserUrl,
    auto_approve: snap.autoApprove,
    selected_model_by_mode: {
      research: { ...snap.selectedModelByMode.research },
      work: { ...snap.selectedModelByMode.work },
    },
    origin,
    seq: ++uiSyncSeq,
  };
}

function uiStateKey(snap: AppStateSnapshot): string {
  const tabs = rightSidebarState.getTabs().map((t) => [t.id, t.kind, t.title, t.filePath ?? null]);
  return JSON.stringify([
    snap.activeMode,
    snap.activeSessionId,
    snap.activeWorkspaceDir,
    snap.activeBranchName,
    snap.settingsOpen,
    snap.activeSettingsTab,
    snap.overviewOpen,
    snap.rightSidebarOpen,
    snap.rightSidebarTab,
    tabs,
    rightSidebarState.getActiveTabId(),
    reviewState.getScope(),
    snap.autoApprove,
    snap.selectedModelByMode.research,
    snap.selectedModelByMode.work,
  ]);
}

function applyIncomingUiState(uiState: RemoteUiState): void {
  // Reject stale out-of-order snapshots while still allowing fresh `seq === 0` fallbacks.
  if (typeof uiState.seq === "number" && uiState.seq > 0 && uiState.seq < lastAppliedSeq) {
    return;
  }
  if (typeof uiState.seq === "number" && uiState.seq > lastAppliedSeq) {
    lastAppliedSeq = uiState.seq;
  }

  applyingDepth++;
  try {
    if (uiState.active_mode === "work" || uiState.active_mode === "research") {
      appState.setActiveMode(uiState.active_mode);
    }
    if (uiState.settings_open) {
      appState.openSettings((uiState.active_settings_tab as SettingsTabId | null) ?? undefined);
    } else {
      appState.setSettingsOpen(false);
    }
    if (uiState.active_session_id !== undefined) {
      appState.selectSession(
        uiState.active_session_id ?? null,
        uiState.workspace_dir ?? null,
      );
    }
    if (uiState.active_branch_name !== undefined) {
      appState.setActiveBranchName(uiState.active_branch_name ?? null);
    }
    // Apply `overview_open` AFTER `selectSession` so `selectSession`'s default doesn't clobber it.
    if (typeof uiState.overview_open === "boolean") {
      appState.setOverviewOpen(uiState.overview_open);
    }
    if (typeof uiState.auto_approve === "boolean") {
      appState.setAutoApprove(uiState.auto_approve);
    }
    if (uiState.selected_model_by_mode) {
      for (const mode of ["research", "work"] as SessionMode[]) {
        const raw = uiState.selected_model_by_mode[mode] as Partial<SelectedModelConfig> | undefined;
        if (raw && typeof raw.provider === "string" && typeof raw.model === "string") {
          appState.setSelectedModel(mode, {
            provider: raw.provider,
            model: raw.model,
            modelLabel: typeof raw.modelLabel === "string" ? raw.modelLabel : raw.model,
            reasoning: raw.reasoning ?? "medium",
            contextWindowLimit:
              typeof raw.contextWindowLimit === "number" ? raw.contextWindowLimit : 0,
          });
        }
      }
    }
    if (Array.isArray(uiState.right_sidebar_tabs)) {
      rightSidebarState.syncMirroredTabs(
        uiState.right_sidebar_tabs,
        uiState.right_sidebar_active_tab_id ?? null,
      );
      for (const tab of uiState.right_sidebar_tabs) {
        if (tab.kind === "browser" && tab.url) {
          const bTab = browserTab(tab.id);
          if (!bTab.page || bTab.page.url !== tab.url) {
            bTab.page = {
              url: tab.url,
              title: tab.title || tab.url,
              back: bTab.page?.back ?? false,
              forward: bTab.page?.forward ?? false,
              loading: false,
            };
          }
        }
      }
    }
    if (uiState.review_scope === "agent_edits" || uiState.review_scope === "uncommitted") {
      reviewState.setScope(uiState.review_scope);
    }
    if (typeof uiState.right_sidebar_open === "boolean") {
      if (
        !Array.isArray(uiState.right_sidebar_tabs) &&
        uiState.right_sidebar_open &&
        uiState.right_sidebar_tab
      ) {
        const tabKey = uiState.right_sidebar_tab as RightSidebarTabId;
        appState.setRightSidebarTab(tabKey);
        try {
          rightSidebarState.openTab({ kind: mapTargetToTabKind(tabKey) });
        } catch {
          // Host capability guard may reject an unavailable tab on this surface.
        }
      }
      appState.setRightSidebarOpen(uiState.right_sidebar_open);
    }
    lastEmittedUiKey = uiStateKey(appState.getSnapshot());
  } finally {
    applyingDepth = Math.max(0, applyingDepth - 1);
  }
}

function applyIncomingLiveEvent(ev: RemoteLiveEvent): void {
  switch (ev.kind) {
    case "draft_text":
      applyRemoteDraftText(ev.text ?? "");
      break;
    case "popover":
      applyRemoteInputPopover(ev.target ?? null);
      break;
    case "focus_composer": {
      const el = document.getElementById("prompt-textarea") as HTMLTextAreaElement | null;
      if (el && document.activeElement !== el) {
        el.focus();
      }
      break;
    }
    case "sidebar_search": {
      const searchInput = document.getElementById("sidebar-search-input") as HTMLInputElement | null;
      if (searchInput && searchInput.value !== (ev.text ?? "")) {
        applyingDepth++;
        try {
          searchInput.value = ev.text ?? "";
          searchInput.dispatchEvent(new Event("input", { bubbles: true }));
        } finally {
          applyingDepth = Math.max(0, applyingDepth - 1);
        }
      }
      break;
    }
    case "scroll": {
      if (ev.target === "messages" && ev.value && typeof ev.value === "object") {
        const ratio = (ev.value as { ratio_y?: unknown }).ratio_y;
        const area = document.getElementById("main-messages-area");
        if (area && typeof ratio === "number" && Number.isFinite(ratio)) {
          const maxScroll = Math.max(0, area.scrollHeight - area.clientHeight);
          suppressScrollEmitUntil = Date.now() + 180;
          area.scrollTop = Math.round(Math.max(0, Math.min(1, ratio)) * maxScroll);
        }
      }
      break;
    }
    case "browser_frame": {
      if (ev.value && typeof ev.value === "object") {
        applyRemoteBrowserFrame(
          ev.target,
          ev.value as RemoteBrowserFramePayload,
          (tabId, url, title) => {
            const tab = browserTab(tabId);
            if (!tab.page) {
              tab.page = { url, title, back: false, forward: false, loading: false };
            } else {
              tab.page.url = url || tab.page.url;
              tab.page.title = title || tab.page.title;
            }
            if (title.trim()) {
              rightSidebarState.updateTabTitle(tabId, title.trim().slice(0, 120));
            }
            document.dispatchEvent(new Event("operon-browser-change"));
          },
        );
      }
      break;
    }
    default:
      break;
  }
}

function syncGreenBorderAttribute(snap: AppStateSnapshot): void {
  if (typeof document === "undefined") return;
  const active = isRemoteBorderActive(snap);
  document.documentElement.dataset.remoteActive = active ? "true" : "false";
}

function stopDevicePolling(): void {
  if (pollTimer !== undefined) {
    window.clearInterval(pollTimer);
    pollTimer = undefined;
  }
}

function ensureDevicePolling(): void {
  const snap = appState.getSnapshot();
  const shouldPoll =
    snap.hostKind === "mobile" &&
    snap.remotePageOpen &&
    Boolean(snap.authAccount) &&
    !snap.remoteStatus.connected;

  if (!shouldPoll) {
    stopDevicePolling();
    return;
  }
  if (pollTimer === undefined) {
    pollTimer = window.setInterval(() => {
      void refreshDevices(true);
    }, DEVICE_POLL_INTERVAL_MS);
  }
}

async function refreshDevices(silent = false): Promise<void> {
  if (isLoadingDevices || !appState.getAuthAccount()) {
    return;
  }
  isLoadingDevices = true;
  if (!silent) {
    cockpitError = "";
    renderRemoteUi();
  }

  try {
    const devices = await listRemoteDevicesIpc();
    appState.setRemoteDevices(devices);
  } catch (err) {
    if (!silent) {
      cockpitError = formatRpcErrorMessage(err);
    }
  } finally {
    isLoadingDevices = false;
    renderRemoteUi();
  }
}

async function handleConnectDevice(device: RemoteDeviceInfo): Promise<void> {
  const targetKey = device.peer_key ?? device.device_id;
  if (connectingPeerKey) return;

  connectingPeerKey = targetKey;
  userInitiatedDisconnect = false;
  clearReconnectTimer();
  reconnectAttempt = 0;
  lastAppliedSeq = 0;
  cockpitError = "";
  renderRemoteUi();
  try {
    const res = await connectRemoteDeviceIpc(targetKey);
    lastConnectedPeerKey = res.device?.peer_key ?? targetKey;
    appState.setRemoteStatus({
      connected: res.connected,
      deviceId: res.device_id,
      device: res.device ?? device,
    });
    appState.setRemotePageOpen(false);
    await refreshSidebarContent();

    // Pull host snapshot immediately as backup if push arrived before listeners settled.
    try {
      const hostUi = await requestRemoteUiSnapshotIpc();
      if (hostUi) {
        applyIncomingUiState(hostUi);
      }
    } catch {
      // Initial push notification covers this when host already cached state.
    }
  } catch (err) {
    cockpitError = formatRpcErrorMessage(err);
  } finally {
    connectingPeerKey = null;
    renderRemoteUi();
  }
}

async function handleDisconnect(): Promise<void> {
  userInitiatedDisconnect = true;
  clearReconnectTimer();
  reconnectAttempt = 0;
  lastConnectedPeerKey = null;
  lastAppliedSeq = 0;
  cockpitError = "";
  try {
    await disconnectRemoteDeviceIpc();
  } catch (err) {
    console.warn("[Remote] Disconnect failed:", err);
  }
  appState.setRemoteStatus({ connected: false, deviceId: null, device: null });
  await refreshSidebarContent();
  renderRemoteUi();
  void refreshDevices(true);
}

function renderConnectedBanner(banner: HTMLElement, device: RemoteDeviceInfo): void {
  banner.hidden = false;
  banner.replaceChildren();

  const left = document.createElement("button");
  left.type = "button";
  left.className = "remote-banner-left";
  left.title = `Connected to ${device.name} (${hostLabel(device.host)}) via P2P WebRTC`;
  left.setAttribute("aria-label", `Connected to ${device.name} (${hostLabel(device.host)})`);
  left.addEventListener("click", () => {
    appState.setRemotePageOpen(true);
  });

  const dot = document.createElement("span");
  dot.className = "remote-status-dot is-connected";
  dot.setAttribute("aria-hidden", "true");
  left.appendChild(dot);

  const hostIcon = document.createElement("span");
  hostIcon.className = `ui-icon ${hostIconClass(device.host)}`;
  hostIcon.setAttribute("aria-hidden", "true");
  left.appendChild(hostIcon);

  const label = document.createElement("span");
  label.className = "remote-banner-title";
  label.textContent = device.name;
  left.appendChild(label);

  const disconnectBtn = document.createElement("button");
  disconnectBtn.type = "button";
  disconnectBtn.className = "remote-banner-disconnect-icon";
  disconnectBtn.title = "Disconnect";
  disconnectBtn.setAttribute("aria-label", "Disconnect");
  const powerIcon = document.createElement("span");
  powerIcon.className = "ui-icon icon-remote-power";
  powerIcon.setAttribute("aria-hidden", "true");
  disconnectBtn.appendChild(powerIcon);
  disconnectBtn.addEventListener("click", (event) => {
    event.stopPropagation();
    void handleDisconnect();
  });

  banner.appendChild(left);
  banner.appendChild(disconnectBtn);
}

function renderRemotePage(page: HTMLElement): void {
  const model = buildRemoteCockpitDisplayModel(appState.getSnapshot());
  page.hidden = !model.showRemotePage;
  if (!model.showRemotePage) {
    page.replaceChildren();
    return;
  }

  page.replaceChildren();

  const header = document.createElement("header");
  header.className = "remote-page-header";

  const backBtn = document.createElement("button");
  backBtn.type = "button";
  backBtn.className = "remote-page-back-btn";
  backBtn.setAttribute("aria-label", "Back");
  const backIcon = document.createElement("span");
  backIcon.className = "ui-icon icon-remote-back";
  backIcon.setAttribute("aria-hidden", "true");
  backBtn.appendChild(backIcon);
  backBtn.addEventListener("click", () => {
    appState.setRemotePageOpen(false);
  });

  const title = document.createElement("h1");
  title.className = "remote-page-title";
  title.textContent = "Remote Control";

  header.appendChild(backBtn);
  header.appendChild(title);

  if (model.viewKind === "device_picker") {
    const refreshBtn = document.createElement("button");
    refreshBtn.type = "button";
    refreshBtn.className = "remote-refresh-btn";
    refreshBtn.disabled = isLoadingDevices;
    refreshBtn.setAttribute("aria-label", "Refresh remote hosts");
    const refreshIcon = document.createElement("span");
    refreshIcon.className = "ui-icon icon-remote-refresh";
    refreshIcon.setAttribute("aria-hidden", "true");
    const refreshText = document.createElement("span");
    refreshText.textContent = isLoadingDevices ? "Scanning..." : "Refresh";
    refreshBtn.append(refreshIcon, refreshText);
    refreshBtn.addEventListener("click", () => {
      void refreshDevices();
    });
    header.appendChild(refreshBtn);
  }

  page.appendChild(header);

  const body = document.createElement("div");
  body.className = "remote-page-body";

  const card = document.createElement("div");
  card.className = "remote-cockpit-card";

  const titleGroup = document.createElement("div");
  titleGroup.className = "remote-cockpit-title-group";
  const cloudIcon = document.createElement("span");
  cloudIcon.className = "ui-icon icon-remote-cloud";
  cloudIcon.setAttribute("aria-hidden", "true");
  const heading = document.createElement("h2");
  heading.className = "remote-cockpit-title";
  heading.textContent =
    model.viewKind === "connected"
      ? "Connected via P2P WebRTC"
      : "Connect to Your Operon Host";
  titleGroup.append(cloudIcon, heading);
  card.appendChild(titleGroup);

  const desc = document.createElement("p");
  desc.className = "remote-cockpit-desc";
  if (model.viewKind === "signed_out") {
    desc.textContent =
      "Sign in with Google to automatically discover your online Operon Desktop, VS Code, or Chrome host over direct encrypted P2P WebRTC.";
  } else if (model.viewKind === "connected" && model.connectedDevice) {
    desc.textContent = `Controlling ${model.connectedDevice.name} (${hostLabel(
      model.connectedDevice.host,
    )}) — Work, Research, and Settings mirror live in both directions.`;
  } else {
    desc.textContent =
      "Pick an online Desktop, VS Code, or Chrome host sharing your Google account to take full control over direct P2P WebRTC.";
  }
  card.appendChild(desc);

  if (cockpitError) {
    const errEl = document.createElement("div");
    errEl.className = "remote-cockpit-error";
    errEl.textContent = cockpitError;
    card.appendChild(errEl);
  }

  if (model.viewKind === "signed_out") {
    const signInBtn = document.createElement("button");
    signInBtn.type = "button";
    signInBtn.className = "remote-primary-btn";
    const gIcon = document.createElement("span");
    gIcon.className = "ui-icon icon-sidebar-google";
    gIcon.setAttribute("aria-hidden", "true");
    const label = document.createElement("span");
    label.textContent = "Sign-In/Up with Google";
    signInBtn.append(gIcon, label);
    signInBtn.addEventListener("click", () => {
      cockpitError = "";
      void signInRemoteGoogleIpc()
        .then((res) => {
          appState.setAuthAccount(res.signed_in ? res.account : null);
          if (res.signed_in) {
            void refreshDevices();
          }
        })
        .catch((err) => {
          cockpitError = formatRpcErrorMessage(err);
          renderRemoteUi();
        });
    });
    card.appendChild(signInBtn);
  } else if (model.viewKind === "connected" && model.connectedDevice) {
    const actions = document.createElement("div");
    actions.className = "remote-connected-actions";

    const returnBtn = document.createElement("button");
    returnBtn.type = "button";
    returnBtn.className = "remote-primary-btn";
    returnBtn.textContent = "Return to Host View";
    returnBtn.addEventListener("click", () => {
      appState.setRemotePageOpen(false);
    });

    const discBtn = document.createElement("button");
    discBtn.type = "button";
    discBtn.className = "remote-disconnect-btn";
    discBtn.textContent = "Disconnect";
    discBtn.addEventListener("click", () => {
      void handleDisconnect();
    });

    actions.append(returnBtn, discBtn);
    card.appendChild(actions);
  } else {
    const list = document.createElement("div");
    list.className = "remote-device-list";

    if (model.devices.length === 0) {
      const empty = document.createElement("div");
      empty.className = "remote-device-empty";
      empty.textContent = isLoadingDevices
        ? "Checking Desktop, VS Code, and Chrome availability..."
        : "No hosts found yet. Sign in with the same Google account on Operon Desktop, VS Code, or Chrome with Remote Control Host enabled.";
      list.appendChild(empty);
    } else {
      const ordered = [...model.devices].sort((a, b) => Number(b.online) - Number(a.online));
      for (const dev of ordered) {
        const key = dev.peer_key ?? dev.device_id;
        const isConnectingThis = connectingPeerKey === key;
        const row = document.createElement("div");
        row.className = dev.online ? "remote-device-row" : "remote-device-row is-offline";

        const meta = document.createElement("div");
        meta.className = "remote-device-meta";

        const icon = document.createElement("span");
        icon.className = `ui-icon ${hostIconClass(dev.host)}`;
        icon.setAttribute("aria-hidden", "true");

        const textWrap = document.createElement("div");
        textWrap.className = "remote-device-text";

        const nameLine = document.createElement("div");
        nameLine.className = "remote-device-name-line";

        const nameEl = document.createElement("div");
        nameEl.className = "remote-device-name";
        nameEl.textContent = dev.name;

        const statusBadge = document.createElement("span");
        statusBadge.className = dev.online
          ? "remote-device-status is-online"
          : "remote-device-status is-offline";
        const statusDot = document.createElement("span");
        statusDot.className = "remote-status-dot";
        const statusText = document.createElement("span");
        statusText.textContent = dev.online ? "Online" : "Offline";
        statusBadge.append(statusDot, statusText);

        nameLine.append(nameEl, statusBadge);

        const subEl = document.createElement("div");
        subEl.className = "remote-device-sub";
        subEl.textContent = `${hostLabel(dev.host)}${
          dev.workspace_dir ? ` · ${dev.workspace_dir}` : ""
        }`;

        textWrap.append(nameLine, subEl);
        meta.append(icon, textWrap);

        const connectBtn = document.createElement("button");
        connectBtn.type = "button";
        connectBtn.className = "remote-connect-btn";
        connectBtn.disabled = !dev.online || connectingPeerKey !== null;
        connectBtn.textContent = isConnectingThis
          ? "Connecting..."
          : dev.online
            ? "Connect"
            : "Offline";
        connectBtn.addEventListener("click", () => {
          void handleConnectDevice(dev);
        });

        row.append(meta, connectBtn);
        list.appendChild(row);
      }
    }
    card.appendChild(list);
  }

  body.appendChild(card);
  page.appendChild(body);
}

function renderRemoteUi(): void {
  const snap = appState.getSnapshot();
  syncGreenBorderAttribute(snap);
  ensureDevicePolling();

  if (snap.hostKind !== "mobile") {
    return;
  }

  const model = buildRemoteCockpitDisplayModel(snap);
  const banner = document.getElementById("remote-status-bar");
  const page = document.getElementById("remote-page-view");

  if (banner) {
    if (model.showConnectedBanner && model.connectedDevice) {
      renderConnectedBanner(banner, model.connectedDevice);
    } else {
      banner.hidden = true;
      banner.replaceChildren();
    }
  }

  if (page) {
    renderRemotePage(page);
  }
}

function scheduleUiSyncPush(host: HostKind, snap: AppStateSnapshot): void {
  if (applyingDepth > 0) return;
  if (host === "mobile" && !snap.remoteStatus.connected) return;
  if (host !== "mobile" && !snap.remoteControlled) return;
  const nextKey = uiStateKey(snap);
  if (nextKey === lastEmittedUiKey) return;
  lastEmittedUiKey = nextKey;

  if (uiSyncTimer !== undefined) {
    window.clearTimeout(uiSyncTimer);
  }
  uiSyncTimer = window.setTimeout(() => {
    const latest = appState.getSnapshot();
    const origin = host === "mobile" ? "client" : "host";
    void sendRemoteUiSyncIpc(snapshotToUiState(latest, origin)).catch(() => {});
  }, 50);
}

/** Initializes the Remote Control page & bidirectional mirroring across all host surfaces. */
export function initRemoteCockpit(host: HostKind): void {
  const rpc = getRpc();

  registerRemoteInputEmitter((ev) => {
    const snap = appState.getSnapshot();
    if (host === "mobile" && !snap.remoteStatus.connected) return;
    if (host !== "mobile" && !snap.remoteControlled) return;
    void sendRemoteLiveEventIpc({
      ...ev,
      origin: host === "mobile" ? "client" : "host",
    }).catch(() => {});
  });

  // Mirror closing input popovers on click-outside across Mobile <-> Host (only when one was open).
  document.addEventListener("click", () => {
    const snap = appState.getSnapshot();
    if (applyingDepth > 0) return;
    if (host === "mobile" && !snap.remoteStatus.connected) return;
    if (host !== "mobile" && !snap.remoteControlled) return;
    const hadPopover = Boolean(document.querySelector(".input-popover"));
    if (!hadPopover) return;
    window.setTimeout(() => {
      if (!document.querySelector(".input-popover")) {
        void sendRemoteLiveEventIpc({
          kind: "popover",
          target: null,
          origin: host === "mobile" ? "client" : "host",
        }).catch(() => {});
      }
    }, 0);
  });

  // Mirror sidebar search keystrokes live on both Mobile and Host.
  const searchEl = document.getElementById("sidebar-search-input") as HTMLInputElement | null;
  searchEl?.addEventListener("input", () => {
    if (applyingDepth > 0) return;
    const snap = appState.getSnapshot();
    if (host === "mobile" && !snap.remoteStatus.connected) return;
    if (host !== "mobile" && !snap.remoteControlled) return;
    void sendRemoteLiveEventIpc({
      kind: "sidebar_search",
      text: searchEl.value,
      origin: host === "mobile" ? "client" : "host",
    }).catch(() => {});
  });

  // Mirror Right Sidebar tab openings/switches/closes live.
  rightSidebarState.subscribe(() => {
    scheduleUiSyncPush(host, appState.getSnapshot());
  });
  reviewState.subscribe(() => {
    scheduleUiSyncPush(host, appState.getSnapshot());
  });

  // Throttled live scroll mirroring for the main conversation pane.
  const messagesArea = document.getElementById("main-messages-area");
  messagesArea?.addEventListener(
    "scroll",
    () => {
      if (Date.now() < suppressScrollEmitUntil || applyingDepth > 0) return;
      const snap = appState.getSnapshot();
      if (host === "mobile" && !snap.remoteStatus.connected) return;
      if (host !== "mobile" && !snap.remoteControlled) return;
      if (scrollMirrorTimer !== undefined) return;
      scrollMirrorTimer = window.setTimeout(() => {
        scrollMirrorTimer = undefined;
        const maxScroll = Math.max(0, messagesArea.scrollHeight - messagesArea.clientHeight);
        const ratio = maxScroll > 0 ? messagesArea.scrollTop / maxScroll : 0;
        void sendRemoteLiveEventIpc({
          kind: "scroll",
          target: "messages",
          value: { ratio_y: Number(ratio.toFixed(4)) },
          origin: host === "mobile" ? "client" : "host",
        }).catch(() => {});
      }, 120);
    },
    { passive: true },
  );

  // Host side (Desktop / VS Code / Chrome): green border + bidirectional UI mirroring.
  if (host !== "mobile") {
    lastEmittedUiKey = uiStateKey(appState.getSnapshot());
    rpc.onNotification<RemoteHostConnectionNotification>(
      "remote.host_connection_changed",
      (payload) => {
        appState.setRemoteControlled(Boolean(payload.controlled));
        if (payload.controlled) {
          // Immediately seed the host's latest view state for the newly connected Mobile peer.
          void sendRemoteUiSyncIpc(snapshotToUiState(appState.getSnapshot(), "host")).catch(
            () => {},
          );
        }
      },
    );
    rpc.onNotification<RemoteUiState>("remote.ui_sync", (payload) => {
      if (payload.origin === "client") {
        applyIncomingUiState(payload);
      }
    });
    rpc.onNotification<RemoteLiveEvent>("remote.live_event", (payload) => {
      if (payload.origin === "client") {
        applyIncomingLiveEvent(payload);
      }
    });
    appState.subscribe((snap) => {
      syncGreenBorderAttribute(snap);
      scheduleUiSyncPush(host, snap);
    });
    syncGreenBorderAttribute(appState.getSnapshot());
    return;
  }

  // Mobile side: dedicated Remote page + P2P state + incoming mirror updates.
  renderRemoteUi();

  void getRemoteStatusIpc()
    .then((status) => {
      appState.setRemoteStatus({
        connected: status.connected,
        deviceId: status.device_id,
        device: status.device ?? null,
      });
    })
    .catch(() => {});

  rpc.onNotification<RemoteUiState>("remote.ui_snapshot", (payload) => {
    applyIncomingUiState(payload);
    appState.setRemotePageOpen(false);
    void refreshSidebarContent();
  });

  rpc.onNotification<RemoteUiState>("remote.ui_sync", (payload) => {
    if (payload.origin === "host" && appState.getRemoteStatus().connected) {
      applyIncomingUiState(payload);
    }
  });

  rpc.onNotification<RemoteLiveEvent>("remote.live_event", (payload) => {
    if (payload.origin === "host" && appState.getRemoteStatus().connected) {
      applyIncomingLiveEvent(payload);
    }
  });

  rpc.onNotification<RemoteDisconnectedNotification>("remote.disconnected", (payload) => {
    appState.setRemoteStatus({ connected: false, deviceId: null, device: null });
    lastAppliedSeq = 0;

    const finishDisconnect = () => {
      cockpitError = payload.reason
        ? `Disconnected from host: ${payload.reason}`
        : "Remote host went offline.";
      appState.setRemotePageOpen(true);
      void refreshSidebarContent();
      void refreshDevices(true);
    };

    // Auto-reconnect on unexpected network drop (Wi-Fi <-> 5G) with exponential backoff.
    if (
      !userInitiatedDisconnect &&
      lastConnectedPeerKey &&
      reconnectAttempt < MAX_RECONNECT_ATTEMPTS &&
      appState.getAuthAccount()
    ) {
      const targetKey = lastConnectedPeerKey;
      const attemptReconnect = () => {
        if (userInitiatedDisconnect || !appState.getAuthAccount()) {
          finishDisconnect();
          return;
        }
        const delayMs = 1000 * 2 ** reconnectAttempt;
        reconnectAttempt++;
        cockpitError = `Connection interrupted — reconnecting (${reconnectAttempt}/${MAX_RECONNECT_ATTEMPTS})...`;
        renderRemoteUi();
        clearReconnectTimer();
        reconnectTimer = window.setTimeout(() => {
          void connectRemoteDeviceIpc(targetKey)
            .then(async (res) => {
              reconnectAttempt = 0;
              cockpitError = "";
              appState.setRemoteStatus({
                connected: res.connected,
                deviceId: res.device_id,
                device: res.device ?? null,
              });
              appState.setRemotePageOpen(false);
              await refreshSidebarContent();
              const hostUi = await requestRemoteUiSnapshotIpc().catch(() => null);
              if (hostUi) applyIncomingUiState(hostUi);
              renderRemoteUi();
            })
            .catch(() => {
              if (reconnectAttempt < MAX_RECONNECT_ATTEMPTS) {
                attemptReconnect();
              } else {
                finishDisconnect();
              }
            });
        }, delayMs);
      };
      attemptReconnect();
      return;
    }

    finishDisconnect();
  });

  let prevPageOpen = appState.getRemotePageOpen();
  appState.subscribe((snap) => {
    const justOpened = snap.remotePageOpen && !prevPageOpen;
    prevPageOpen = snap.remotePageOpen;

    if (justOpened && snap.authAccount && !snap.remoteStatus.connected) {
      void refreshDevices();
    }
    scheduleUiSyncPush(host, snap);
    renderRemoteUi();
  });
}
