/**
 * Type definitions for the cross-surface Session Summary / Overview Panel
 * (`apps/ui/src/ts/main-content/summary-panel/types.ts`).
 */

import type { RightSidebarTabId } from "../../shared/state.js";
import type { HostKind, SessionSummary } from "../../shared/types.js";

/** Responsive layout modes supported by `#summary-panel`. */
export type SummaryPanelLayoutMode = "hidden" | "docked" | "floating" | "bottom-sheet";

/** Primary navigation actions displayed at the top of the Summary Panel. */
export type SummaryNavActionId = RightSidebarTabId;

/** Inline sub-view modes shown when `right-sidebar/` is not mounted or when inspecting an item. */
export type SummarySubView =
  | { kind: "overview" }
  | { kind: "action"; target: SummaryNavActionId }
  | { kind: "artifact"; artifactId: string }
  | { kind: "media"; mediaId: string };

/** Descriptor for one of the four primary navigation rows (`Review`, `Files`, `Terminal`, `Side Chat`). */
export interface SummaryNavActionDescriptor {
  id: SummaryNavActionId;
  label: string;
  iconClass: string;
  count: number;
  isActive: boolean;
}

/** Modified file summary used inside the inline Review preview. */
export interface SummaryModifiedFileItem {
  path: string;
  fileName: string;
  insertions: number;
  deletions: number;
  status: "running" | "completed" | "failed";
}

/** Touched workspace file entry used inside the inline Files preview. */
export interface SummaryTouchedFileItem {
  path: string;
  fileName: string;
  action: string;
}

/** Shell command execution entry used inside the inline Terminal preview. */
export interface SummaryCommandItem {
  callId: string;
  command: string;
  status: "running" | "completed" | "failed";
  outputPreview: string;
}

/** Artifact entry extracted from `create_plan` or `.operon/*.md` / walkthrough writes. */
export interface SummaryArtifactItem {
  id: string;
  title: string;
  path: string;
  kind: "walkthrough" | "plan" | "document";
  previewContent: string;
}

/** Media attachment entry extracted from `media_ref` user blocks or `view_media` calls. */
export interface SummaryMediaItem {
  mediaId: string;
  filename: string;
  mimeType: string;
  sizeBytes: number;
}

/**
 * Pure, DOM-free view model for `#summary-panel`.
 * Computed deterministically from `AppStateSnapshot`, `SessionSummary[]`,
 * `UiConversationItem[]`, and the current stage width.
 */
export interface SummaryPanelDisplayModel {
  hostKind: HostKind;
  eligible: boolean;
  isOpen: boolean;
  layoutMode: SummaryPanelLayoutMode;
  canDock: boolean;
  activeSession: SessionSummary | null;
  navActions: SummaryNavActionDescriptor[];
  artifacts: SummaryArtifactItem[];
  media: SummaryMediaItem[];
  modifiedFiles: SummaryModifiedFileItem[];
  touchedFiles: SummaryTouchedFileItem[];
  commands: SummaryCommandItem[];
}
