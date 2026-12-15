/**
 * Type definitions for Assistant WorkGroups, timeline checkpoints, and tool cards
 * (`apps/ui/src/ts/main-content/messages/asistant/work-group/types.ts`).
 */

export type WorkGroupToolStatus = "running" | "completed" | "failed";

export interface WorkGroupToolItem {
  kind: "tool";
  call_id: string;
  tool_name: string;
  tool_title: string;
  tool_args: string;
  tool_result: string;
  file_outcomes?: import("../../../../shared/types.js").FileOutcome[];
  tool_status: WorkGroupToolStatus;
  duration_ms?: number;
  subagent_session_id?: string | null;
  is_expanded: boolean;
}

export interface WorkGroupThinkingItem {
  kind: "thinking";
  thinking_text: string;
  is_expanded: boolean;
}

export type WorkGroupItem = WorkGroupToolItem | WorkGroupThinkingItem;

export interface WorkGroupData {
  span_id?: string;
  items: WorkGroupItem[];
  is_active: boolean;
  is_expanded: boolean;
  elapsed_secs: number;
}
