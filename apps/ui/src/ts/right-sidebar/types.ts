/**
 * Type definitions for the cross-surface Right Sidebar, Tabbar,
 * Shared Second Topbar, and Explorer UI (`apps/ui/src/ts/right-sidebar/types.ts`).
 */

import type { RightSidebarTabId } from "../shared/state.js";
import type { HostKind, SessionMode } from "../shared/types.js";
import type {
  SummaryArtifactItem,
  SummaryBackgroundTaskItem,
  SummaryMediaItem,
} from "../main-content/summary-panel/types.js";

import type { WorkGroupToolItem } from "../main-content/messages/asistant/work-group/types.js";

/** Tab / quick-action kinds hosted inside `#right-sidebar`. */
export type RightSidebarTabKind =
  "explorer" | "review" | "terminal" | "browser" | "side-chat" | "artifacts";

/** Quick-action identifiers shown in the Right Sidebar Empty State. */
export type RightSidebarQuickActionId = RightSidebarTabId;

/** Single opened tab rendered inside the First Topbar (`right-sidebar/topbar/`). */
export interface RightSidebarTab {
  id: string;
  kind: RightSidebarTabKind;
  title: string;
  iconClass: string;
  filePath?: string;
  workspaceDir?: string | null;
  fileIconSrc?: string | null;
  closable: boolean;
}

/** Breadcrumb segment rendered in the Shared Second Topbar (`right-sidebar/second-topbar/`). */
export interface SecondTopbarBreadcrumb {
  label: string;
  path: string;
  isFile: boolean;
  fileIconSrc?: string | null;
}

/** Descriptor for one of the five Empty State quick actions. */
export interface RightSidebarQuickAction {
  id: RightSidebarQuickActionId;
  label: string;
  iconClass: string;
  isActive: boolean;
}

/** Modified file item formatted with separated basename and directory path. */
export interface RightSidebarModifiedFileItem {
  path: string;
  fileName: string;
  dirPath: string;
  insertions: number;
  deletions: number;
  status: "running" | "completed" | "failed";
}

/** Layout presentation mode for `#right-sidebar`. */
export type RightSidebarLayoutMode = "hidden" | "docked" | "overlay";

/**
 * Pure, DOM-free view model for the Right Sidebar shell, Tabbar, and Empty State.
 */
export interface RightSidebarDisplayModel {
  hostKind: HostKind;
  effectiveHostKind: HostKind;
  mode: SessionMode;
  sessionId: string | null;
  media: SummaryMediaItem[];
  totalMediaCount: number;
  subAgents: WorkGroupToolItem[];
  isOpen: boolean;
  layoutMode: RightSidebarLayoutMode;
  tabs: RightSidebarTab[];
  activeTabId: string | null;
  activeTab: RightSidebarTab | null;
  isEmptyState: boolean;
  explorerSidebarOpen: boolean;
  searchQuery: string;
  quickActions: RightSidebarQuickAction[];
  artifacts: SummaryArtifactItem[];
  totalArtifactCount: number;
  backgroundTasks: SummaryBackgroundTaskItem[];
  totalBackgroundTaskCount: number;
  modifiedFiles: RightSidebarModifiedFileItem[];
  totalModifiedCount: number;
}
