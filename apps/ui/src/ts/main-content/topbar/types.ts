/**
 * TypeScript interfaces for the cross-surface Main Content Topbar.
 *
 * Defines the pure view-model (`TopbarDisplayModel`) computed from shared
 * `AppStateSnapshot` and `SessionSummary[]`, plus submenu identifiers so
 * DOM rendering and unit tests remain strictly separated.
 */

import type { HostKind, OpenInTarget, SessionMode, SessionSummary } from "../../shared/types.js";

/** Cascading submenu identifiers inside the Topbar `•••` overflow dropdown. */
export type TopbarSubmenuKind = "copy" | "open_in";

/**
 * Pure, DOM-free presentation state for `#main-content-topbar`.
 * Every surface rule (`desktop`, `mobile`, `vscode`, `chrome`) and empty-vs-active
 * session rule is computed into this struct before touching the DOM.
 */
export interface TopbarDisplayModel {
  hostKind: HostKind;
  activeMode: SessionMode;
  activeSession: SessionSummary | null;
  hasActiveSession: boolean;
  sessionTitle: string;
  mobileModeLabel: "Research" | "Work";
  isResearchMode: boolean;

  // Visibility of main topbar regions & buttons
  showLeftTitle: boolean;
  showMobileModeTitle: boolean;
  showMobileSessionTitle: boolean;
  showMoreButton: boolean;
  showSettingsButton: boolean;
  showNewChatButton: boolean;
  showShareButton: boolean;
  showSummaryButton: boolean;
  showRightSidebarButton: boolean;

  // Active toggle highlights (pill background)
  summaryActive: boolean;
  rightSidebarActive: boolean;

  // Items that move into the `•••` dropdown on narrower surfaces
  overflowShareInMore: boolean;
  overflowSummaryInMore: boolean;
  overflowRightSidebarInMore: boolean;
  overflowSettingsInMore: boolean;

  // Capability flags inside the `•••` dropdown
  canCopyWorkingDir: boolean;
  canOpenIn: boolean;
  canOpenWorkspaceTargets: boolean;
  canMoveToProject: boolean;
}

/** Coordinates for viewport-clamped floating menus and cascading submenus. */
export interface FloatingMenuCoords {
  left: number;
  top: number;
}

/** Optional metadata for `Open in >` target entries. */
export interface OpenInAppDescriptor {
  target: OpenInTarget;
  label: string;
  iconClass: string;
}
