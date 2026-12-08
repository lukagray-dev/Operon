/**
 * Type helpers for the General Settings panel
 * (`apps/ui/src/ts/settings/main-content/general/types.ts`).
 */

import type { AppConfig, ProfileConfig } from "../../../shared/types.js";

/** Supported Google Drive attachment sync size limits in bytes. */
export interface MediaSyncSizeOption {
  bytes: number;
  label: string;
}

export const MEDIA_SYNC_SIZE_OPTIONS: readonly MediaSyncSizeOption[] = [
  { bytes: 5 * 1024 * 1024, label: "5 MB" },
  { bytes: 10 * 1024 * 1024, label: "10 MB" },
  { bytes: 25 * 1024 * 1024, label: "25 MB" },
  { bytes: 50 * 1024 * 1024, label: "50 MB" },
];

export interface GeneralPanelState {
  app: AppConfig;
  profile: ProfileConfig;
  syncStatusText: string;
  isSyncing: boolean;
}
