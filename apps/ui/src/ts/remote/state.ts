/**
 * Pure state derivation for the Mobile Remote Cockpit (`apps/ui/src/ts/remote/state.ts`).
 *
 * Kept 100% DOM-free so visibility and host-capability transitions are unit-tested in Node.
 */

import type { AppStateSnapshot } from "../shared/state.js";
import type { RemoteCockpitDisplayModel } from "./types.js";

/**
 * Returns `true` when the Mobile shell is in `Work` mode (Remote Cockpit)
 * and has not yet paired with a Desktop / VS Code host.
 */
export function isMobileRemoteDisconnected(snapshot: AppStateSnapshot): boolean {
  return (
    snapshot.hostKind === "mobile" &&
    snapshot.activeMode === "work" &&
    !snapshot.remoteStatus.connected
  );
}

/** Derives the Remote Cockpit UI view model from `appState`. */
export function buildRemoteCockpitDisplayModel(
  snapshot: AppStateSnapshot,
): RemoteCockpitDisplayModel {
  if (snapshot.hostKind !== "mobile" || snapshot.activeMode !== "work") {
    return {
      viewKind: "hidden",
      showPickerPanel: false,
      showConnectedBanner: false,
      connectedDevice: null,
      devices: [],
    };
  }

  if (snapshot.remoteStatus.connected && snapshot.remoteStatus.deviceId) {
    return {
      viewKind: "connected",
      showPickerPanel: false,
      showConnectedBanner: true,
      connectedDevice: snapshot.remoteStatus.device ?? {
        device_id: snapshot.remoteStatus.deviceId,
        name: snapshot.remoteStatus.deviceId,
        host: "desktop",
        online: true,
      },
      devices: snapshot.remoteStatus.devices,
    };
  }

  if (!snapshot.authAccount) {
    return {
      viewKind: "signed_out",
      showPickerPanel: true,
      showConnectedBanner: false,
      connectedDevice: null,
      devices: [],
    };
  }

  return {
    viewKind: "device_picker",
    showPickerPanel: true,
    showConnectedBanner: false,
    connectedDevice: null,
    devices: snapshot.remoteStatus.devices,
  };
}
