/**
 * JSON-RPC 2.0 adapter for P2P WebRTC Remote Control (`apps/ui/src/ts/remote/ipc.ts`).
 */

import { buildGoogleSignInParams, type GoogleSignInOverrides } from "../shared/authError.js";
import { getRpc } from "../shared/rpc.js";
import type {
  AuthStatusResult,
  RemoteConnectResult,
  RemoteDeviceInfo,
  RemoteDevicesResult,
  RemoteLiveEvent,
  RemoteStatusResult,
  RemoteUiState,
} from "../shared/types.js";

/** Lists Desktop / VS Code / Chrome hosts sharing the signed-in Google account. */
export async function listRemoteDevicesIpc(): Promise<RemoteDeviceInfo[]> {
  const res = await getRpc().call<RemoteDevicesResult>("remote.devices", {});
  return res.devices;
}

/** Queries the current Mobile P2P Remote Control connection status. */
export function getRemoteStatusIpc(): Promise<RemoteStatusResult> {
  return getRpc().call<RemoteStatusResult>("remote.status", {});
}

/** Connects directly over `str0m` P2P WebRTC to `peerKeyOrDeviceId`. */
export function connectRemoteDeviceIpc(peerKeyOrDeviceId: string): Promise<RemoteConnectResult> {
  return getRpc().call<RemoteConnectResult>("remote.connect", { device_id: peerKeyOrDeviceId });
}

/** Disconnects from the active Remote Control host. */
export function disconnectRemoteDeviceIpc(): Promise<RemoteStatusResult> {
  return getRpc().call<RemoteStatusResult>("remote.disconnect", {});
}

/** Fetches the connected host's latest UI navigation snapshot. */
export async function requestRemoteUiSnapshotIpc(): Promise<RemoteUiState | null> {
  const res = await getRpc().call<{ state: RemoteUiState | null }>(
    "remote.request_ui_snapshot",
    {},
  );
  return res.state ?? null;
}

/** Sends a UI navigation update for AnyDesk-style bidirectional mirroring. */
export async function sendRemoteUiSyncIpc(state: RemoteUiState): Promise<void> {
  await getRpc().call<{ ok: boolean }>(
    "remote.ui_sync",
    state as unknown as Record<string, unknown>,
  );
}

/** Sends a high-frequency fire-and-forget UI interaction (`draft_text`, `popover`, `click`). */
export async function sendRemoteLiveEventIpc(event: RemoteLiveEvent): Promise<void> {
  await getRpc().call<{ ok: boolean }>(
    "remote.live_event",
    event as unknown as Record<string, unknown>,
  );
}

/** Initiates Google OAuth PKCE sign-in directly from the Remote Control page. */
export function signInRemoteGoogleIpc(
  overrides?: GoogleSignInOverrides,
): Promise<AuthStatusResult> {
  return getRpc().call<AuthStatusResult>("auth.signin", buildGoogleSignInParams(overrides));
}
