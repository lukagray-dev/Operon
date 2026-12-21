/**
 * Pure presentation types for the dedicated Mobile Remote Control page (`apps/ui/src/ts/remote/`).
 */

import type { RemoteDeviceInfo } from "../shared/types.js";

export type RemoteCockpitViewKind =
  | "hidden"
  | "signed_out"
  | "device_picker"
  | "connected";

export interface RemoteCockpitDisplayModel {
  viewKind: RemoteCockpitViewKind;
  showRemotePage: boolean;
  showConnectedBanner: boolean;
  showWorkModeOption: boolean;
  remoteBorderActive: boolean;
  connectedDevice: RemoteDeviceInfo | null;
  devices: RemoteDeviceInfo[];
}
