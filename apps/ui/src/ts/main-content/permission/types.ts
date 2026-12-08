/**
 * Types for interactive Tool Approval & Out-of-Bounds Directory prompts
 * (`apps/ui/src/ts/main-content/permission/types.ts`).
 */

export type ApprovalPromptKind = "tool_approval" | "oob_directory";

export interface PendingApprovalPrompt {
  request_id: string;
  session_id: string;
  kind: ApprovalPromptKind;
  tool: string;
  path: string | null;
  reason: string;
  args_json: string;
  displayAction: string;
  displayTarget: string;
}
