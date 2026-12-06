/**
 * View-model interfaces used to render grouped sections inside the Left Sidebar.
 */

import type { SessionMode, SessionSummary } from "../shared/types.js";

/** A workspace folder group containing all Work conversations rooted at `workspace`. */
export interface SidebarProjectGroup {
  workspace: string;
  name: string;
  sessions: SessionSummary[];
}

/** Pre-grouped and pre-filtered sidebar payload ready for deterministic DOM rendering. */
export interface SidebarRenderModel {
  mode: SessionMode;
  projects: SidebarProjectGroup[];
  chats: SessionSummary[];
  whatsapp: SessionSummary[];
  telegram: SessionSummary[];
}
