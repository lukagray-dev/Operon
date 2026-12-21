/**
 * Pure state derivation for P2P WebRTC Remote Control (`apps/ui/src/ts/remote/state.ts`).
 *
 * Kept 100% DOM-free so visibility, Work-mode gating, green-border state, and
 * host transitions are deterministically unit-tested in Node.
 */

import type { AppStateSnapshot } from "../shared/state.js";
import type { RemoteCockpitDisplayModel } from "./types.js";

/**
 * Returns `true` when the Mobile Work mode option should be hidden/unavailable
 * (i.e. on Mobile with no active P2P connection to a Desktop/VS Code/Chrome host).
 */
export function isMobileRemoteDisconnected(snapshot: AppStateSnapshot): boolean {
  return snapshot.hostKind === "mobile" && !snapshot.remoteStatus.connected;
}

/**
 * Returns `true` when the green remote-control border outline should wrap `#app`:
 * - On **Mobile**: while actively connected to a host.
 * - On **Desktop / VS Code / Chrome**: while actively controlled by a Mobile peer.
 */
export function isRemoteBorderActive(snapshot: AppStateSnapshot): boolean {
  return snapshot.hostKind === "mobile"
    ? snapshot.remoteStatus.connected
    : snapshot.remoteControlled;
}

/** Derives the Remote Control view model from `appState`. */
export function buildRemoteCockpitDisplayModel(
  snapshot: AppStateSnapshot,
): RemoteCockpitDisplayModel {
  const showWorkModeOption =
    snapshot.hostKind !== "mobile" || snapshot.remoteStatus.connected;
  const remoteBorderActive = isRemoteBorderActive(snapshot);

  if (snapshot.hostKind !== "mobile") {
    return {
      viewKind: "hidden",
      showRemotePage: false,
      showConnectedBanner: false,
      showWorkModeOption,
      remoteBorderActive,
      connectedDevice: null,
      devices: [],
    };
  }

  const showConnectedBanner = snapshot.remoteStatus.connected && !snapshot.remotePageOpen;

  if (snapshot.remoteStatus.connected && snapshot.remoteStatus.deviceId) {
    return {
      viewKind: "connected",
      showRemotePage: snapshot.remotePageOpen,
      showConnectedBanner,
      showWorkModeOption,
      remoteBorderActive,
      connectedDevice: snapshot.remoteStatus.device ?? {
        device_id: snapshot.remoteStatus.deviceId,
        name: snapshot.remoteStatus.deviceId,
        host: "desktop",
        online: true,
      },
      devices: snapshot.remoteStatus.devices,
    };
  }

  if (!snapshot.remotePageOpen) {
    return {
      viewKind: "hidden",
      showRemotePage: false,
      showConnectedBanner: false,
      showWorkModeOption,
      remoteBorderActive,
      connectedDevice: null,
      devices: snapshot.remoteStatus.devices,
    };
  }

  if (!snapshot.authAccount) {
    return {
      viewKind: "signed_out",
      showRemotePage: true,
      showConnectedBanner: false,
      showWorkModeOption,
      remoteBorderActive,
      connectedDevice: null,
      devices: [],
    };
  }

  return {
    viewKind: "device_picker",
    showRemotePage: true,
    showConnectedBanner: false,
    showWorkModeOption,
    remoteBorderActive,
    connectedDevice: null,
    devices: snapshot.remoteStatus.devices,
  };
}
