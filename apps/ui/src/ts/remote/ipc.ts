/**
 * JSON-RPC 2.0 adapter for the Mobile Remote Cockpit (`apps/ui/src/ts/remote/ipc.ts`).
 */

import { buildGoogleSignInParams, type GoogleSignInOverrides } from "../shared/authError.js";
import { getRpc } from "../shared/rpc.js";
import type {
  AuthStatusResult,
  RemoteConnectResult,
  RemoteDeviceInfo,
  RemoteDevicesResult,
  RemoteStatusResult,
} from "../shared/types.js";

/** Lists paired online Desktop / VS Code hosts sharing the signed-in Google account. */
export async function listRemoteDevicesIpc(): Promise<RemoteDeviceInfo[]> {
  const res = await getRpc().call<RemoteDevicesResult>("remote.devices", {});
  return res.devices;
}

/** Queries the current Mobile Remote Cockpit connection status. */
export function getRemoteStatusIpc(): Promise<RemoteStatusResult> {
  return getRpc().call<RemoteStatusResult>("remote.status", {});
}

/** Connects the Mobile Remote Cockpit to `deviceId`. */
export function connectRemoteDeviceIpc(deviceId: string): Promise<RemoteConnectResult> {
  return getRpc().call<RemoteConnectResult>("remote.connect", { device_id: deviceId });
}

/** Disconnects from the active Remote Cockpit host. */
export function disconnectRemoteDeviceIpc(): Promise<RemoteStatusResult> {
  return getRpc().call<RemoteStatusResult>("remote.disconnect", {});
}

/** Initiates Google OAuth PKCE sign-in directly from the Remote Cockpit prompt. */
export function signInRemoteGoogleIpc(overrides?: GoogleSignInOverrides): Promise<AuthStatusResult> {
  return getRpc().call<AuthStatusResult>("auth.signin", buildGoogleSignInParams(overrides));
}
