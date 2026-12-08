/**
 * Type definitions for the Settings Navigation Sidebar
 * (`apps/ui/src/ts/settings/left-sidebar/types.ts`).
 */

import type { SettingsTabId } from "../../shared/types.js";

/** Metadata descriptor for one Settings sidebar category row. */
export interface SettingsCategoryItem {
  id: SettingsTabId;
  label: string;
  iconClass: string;
  description: string;
}
