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

/** Descriptor shared with the sidebar navigation. */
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

/** Media attachment entry extracted from uploaded `media_ref` user blocks. */
export interface SummaryMediaItem {
  mediaId: string;
  filename: string;
  mimeType: string;
  sizeBytes: number;
}

/** Background shell task entry tracked from `run_command` and `manage_task` calls. */
export interface SummaryBackgroundTaskItem {
  taskId: string;
  command: string;
  status: "running" | "completed" | "failed";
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
  backgroundTasks: SummaryBackgroundTaskItem[];
  media: SummaryMediaItem[];
  modifiedFiles: SummaryModifiedFileItem[];
  touchedFiles: SummaryTouchedFileItem[];
  commands: SummaryCommandItem[];
}
