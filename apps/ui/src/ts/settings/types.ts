/**
 * Shared TypeScript interfaces for the Settings UI feature slice
 * (`apps/ui/src/ts/settings/`).
 */

import type { HostKind, SettingsBundle, SettingsTabId } from "../shared/types.js";

/** Navigation step used on Mobile (`categories` index page -> `detail` panel page). */
export type MobileSettingsView = "categories" | "detail";

/** Capability status badge metadata evaluated per host surface. */
export interface SettingsAvailability {
  desktopOnly: boolean;
  badgeLabel: string | null;
}

/** Reactive state snapshot managed by `SettingsStateManager`. */
export interface SettingsStateSnapshot {
  activeTab: SettingsTabId;
  mobileView: MobileSettingsView;
  loading: boolean;
  bundle: SettingsBundle | null;
  hostKind: HostKind;
}

/** Lifecycle contract implemented by each Settings panel view controller. */
export interface SettingsPanelController {
  render(container: HTMLElement, bundle: SettingsBundle, host: HostKind): void;
  onActivate?(bundle: SettingsBundle, host: HostKind): void;
  onDeactivate?(): void;
}
