/**
 * Mobile Remote Cockpit Controller (`apps/ui/src/ts/remote/cockpit.ts`).
 *
 * When `host === "mobile"` and `activeMode === "work"`:
 * - Disconnected: renders a Liquid Glass Remote Cockpit card inside `#main-messages-area`
 *   prompting Google sign-in or displaying online Desktop / VS Code hosts from `remote.devices`.
 * - Connected: displays a compact `#remote-status-bar` strip with device info & Disconnect
 *   action while proxying `session.*`, `workspace.*`, `approval.respond`, and `ask.respond`
 *   transparently through `operon-bridge::remote::client`.
 */

import { refreshSidebarContent } from "../left-sidebar/sidebar.js";
import { messagesState } from "../main-content/messages/shared/state.js";
import { formatRpcErrorMessage } from "../shared/authError.js";
import { appState } from "../shared/state.js";
import type { HostKind, RemoteDeviceInfo } from "../shared/types.js";
import {
  connectRemoteDeviceIpc,
  disconnectRemoteDeviceIpc,
  getRemoteStatusIpc,
  listRemoteDevicesIpc,
  signInRemoteGoogleIpc,
} from "./ipc.js";
import { buildRemoteCockpitDisplayModel } from "./state.js";

let isLoadingDevices = false;
let cockpitError = "";
let autoFetchedForAuth = false;

async function refreshDevices(): Promise<void> {
  if (isLoadingDevices || !appState.getAuthAccount()) {
    return;
  }
  isLoadingDevices = true;
  cockpitError = "";
  renderRemoteCockpit();

  try {
    const devices = await listRemoteDevicesIpc();
    appState.setRemoteDevices(devices);
  } catch (err) {
    cockpitError = formatRpcErrorMessage(err);
  } finally {
    isLoadingDevices = false;
    renderRemoteCockpit();
  }
}

async function handleConnectDevice(device: RemoteDeviceInfo): Promise<void> {
  cockpitError = "";
  renderRemoteCockpit();
  try {
    const res = await connectRemoteDeviceIpc(device.device_id);
    appState.setRemoteStatus({
      connected: res.connected,
      deviceId: res.device_id,
      device: res.device ?? device,
    });
    appState.selectSession(null, res.device?.workspace_dir ?? device.workspace_dir ?? null);
    await refreshSidebarContent();
  } catch (err) {
    cockpitError = formatRpcErrorMessage(err);
    renderRemoteCockpit();
  }
}

async function handleDisconnect(): Promise<void> {
  cockpitError = "";
  try {
    await disconnectRemoteDeviceIpc();
  } catch (err) {
    console.warn("[RemoteCockpit] Disconnect failed:", err);
  }
  appState.setRemoteStatus({ connected: false, deviceId: null, device: null });
  const activeId = appState.getActiveSessionId();
  if (activeId && (activeId.startsWith("wrk_") || activeId.startsWith("chn_"))) {
    appState.selectSession(null, null);
  }
  await refreshSidebarContent();
  await refreshDevices();
}

function renderConnectedBanner(banner: HTMLElement, device: RemoteDeviceInfo): void {
  banner.hidden = false;
  banner.replaceChildren();

  const left = document.createElement("div");
  left.className = "remote-banner-left";

  const dot = document.createElement("span");
  dot.className = "remote-status-dot";
  dot.setAttribute("aria-hidden", "true");
  left.appendChild(dot);

  const hostIcon = document.createElement("span");
  hostIcon.className = `ui-icon ${
    device.host === "vscode" ? "icon-remote-vscode" : "icon-remote-desktop"
  }`;
  hostIcon.setAttribute("aria-hidden", "true");
  left.appendChild(hostIcon);

  const label = document.createElement("span");
  label.className = "remote-banner-title";
  label.textContent = `${device.name} (${device.host === "vscode" ? "VS Code" : "Desktop"})`;
  left.appendChild(label);

  const disconnectBtn = document.createElement("button");
  disconnectBtn.type = "button";
  disconnectBtn.className = "remote-disconnect-btn";
  const powerIcon = document.createElement("span");
  powerIcon.className = "ui-icon icon-remote-power";
  powerIcon.setAttribute("aria-hidden", "true");
  const btnText = document.createElement("span");
  btnText.textContent = "Disconnect";
  disconnectBtn.appendChild(powerIcon);
  disconnectBtn.appendChild(btnText);
  disconnectBtn.addEventListener("click", () => {
    void handleDisconnect();
  });

  banner.appendChild(left);
  banner.appendChild(disconnectBtn);
}

function renderPickerPanel(panel: HTMLElement): void {
  const snapshot = appState.getSnapshot();
  const model = buildRemoteCockpitDisplayModel(snapshot);
  // Let users read locally synced Drive Work threads cleanly when a populated session is open.
  const viewingPopulatedSession =
    snapshot.activeSessionId !== null && messagesState.getItems().length > 0;
  const visible = model.showPickerPanel && !viewingPopulatedSession;
  panel.hidden = !visible;
  if (!visible) {
    panel.replaceChildren();
    return;
  }

  panel.replaceChildren();

  const card = document.createElement("div");
  card.className = "remote-cockpit-card";

  const header = document.createElement("div");
  header.className = "remote-cockpit-header";

  const titleGroup = document.createElement("div");
  titleGroup.className = "remote-cockpit-title-group";

  const cloudIcon = document.createElement("span");
  cloudIcon.className = "ui-icon icon-remote-cloud";
  cloudIcon.setAttribute("aria-hidden", "true");

  const heading = document.createElement("h2");
  heading.className = "remote-cockpit-title";
  heading.textContent = "Remote Work Cockpit";

  titleGroup.appendChild(cloudIcon);
  titleGroup.appendChild(heading);
  header.appendChild(titleGroup);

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
    refreshBtn.appendChild(refreshIcon);
    refreshBtn.appendChild(refreshText);
    refreshBtn.addEventListener("click", () => {
      void refreshDevices();
    });
    header.appendChild(refreshBtn);
  }

  card.appendChild(header);

  const desc = document.createElement("p");
  desc.className = "remote-cockpit-desc";
  desc.textContent =
    model.viewKind === "signed_out"
      ? "Sign in with Google to pair with your online Operon Desktop or VS Code workstation."
      : "Select an online Desktop or VS Code host sharing your Google account to run Work tasks remotely.";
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
    signInBtn.appendChild(gIcon);
    signInBtn.appendChild(label);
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
          renderRemoteCockpit();
        });
    });
    card.appendChild(signInBtn);
  } else {
    const list = document.createElement("div");
    list.className = "remote-device-list";

    if (model.devices.length === 0) {
      const empty = document.createElement("div");
      empty.className = "remote-device-empty";
      empty.textContent = isLoadingDevices
        ? "Checking Desktop & VS Code availability..."
        : "No paired Desktop or VS Code hosts found yet. Sign in on Desktop or VS Code with Remote Control Host enabled.";
      list.appendChild(empty);
    } else {
      const orderedDevices = [...model.devices].sort((a, b) => Number(b.online) - Number(a.online));
      for (const dev of orderedDevices) {
        const row = document.createElement("div");
        row.className = dev.online ? "remote-device-row" : "remote-device-row is-offline";

        const meta = document.createElement("div");
        meta.className = "remote-device-meta";

        const icon = document.createElement("span");
        icon.className = `ui-icon ${
          dev.host === "vscode" ? "icon-remote-vscode" : "icon-remote-desktop"
        }`;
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
        subEl.textContent = `${dev.host === "vscode" ? "VS Code" : "Desktop"}${
          dev.workspace_dir ? ` · ${dev.workspace_dir}` : ""
        }`;

        textWrap.appendChild(nameLine);
        textWrap.appendChild(subEl);
        meta.appendChild(icon);
        meta.appendChild(textWrap);

        const connectBtn = document.createElement("button");
        connectBtn.type = "button";
        connectBtn.className = "remote-connect-btn";
        connectBtn.disabled = !dev.online;
        connectBtn.textContent = dev.online ? "Connect" : "Offline";
        connectBtn.addEventListener("click", () => {
          void handleConnectDevice(dev);
        });

        row.appendChild(meta);
        row.appendChild(connectBtn);
        list.appendChild(row);
      }
    }
    card.appendChild(list);
  }

  panel.appendChild(card);
}

function renderRemoteCockpit(): void {
  const model = buildRemoteCockpitDisplayModel(appState.getSnapshot());
  const banner = document.getElementById("remote-status-bar");
  const panel = document.getElementById("remote-cockpit-panel");

  if (banner) {
    if (model.showConnectedBanner && model.connectedDevice) {
      renderConnectedBanner(banner, model.connectedDevice);
    } else {
      banner.hidden = true;
      banner.replaceChildren();
    }
  }

  if (panel) {
    renderPickerPanel(panel);
  }
}

/** Initializes the Mobile Remote Cockpit module (`apps/ui/src/ts/remote/cockpit.ts`). */
export function initRemoteCockpit(host: HostKind): void {
  if (host !== "mobile") {
    return;
  }

  renderRemoteCockpit();

  void getRemoteStatusIpc()
    .then((status) => {
      appState.setRemoteStatus({
        connected: status.connected,
        deviceId: status.device_id,
        device: status.device ?? null,
      });
    })
    .catch(() => {});

  messagesState.onFullReset(() => {
    renderRemoteCockpit();
  });

  messagesState.subscribe(() => {
    renderRemoteCockpit();
  });

  appState.subscribe((snapshot) => {
    if (
      snapshot.hostKind === "mobile" &&
      snapshot.activeMode === "work" &&
      snapshot.authAccount &&
      !snapshot.remoteStatus.connected &&
      !autoFetchedForAuth
    ) {
      autoFetchedForAuth = true;
      void refreshDevices();
    }
    if (!snapshot.authAccount) {
      autoFetchedForAuth = false;
    }
    renderRemoteCockpit();
  });
}
