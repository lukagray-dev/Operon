/**
 * Pure presentation types for the Mobile Remote Cockpit (`apps/ui/src/ts/remote/`).
 */

import type { RemoteDeviceInfo } from "../shared/types.js";

export type RemoteCockpitViewKind =
  | "hidden"
  | "signed_out"
  | "device_picker"
  | "connected";

export interface RemoteCockpitDisplayModel {
  viewKind: RemoteCockpitViewKind;
  showPickerPanel: boolean;
  showConnectedBanner: boolean;
  connectedDevice: RemoteDeviceInfo | null;
  devices: RemoteDeviceInfo[];
}
