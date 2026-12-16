import type { SessionMode } from "../../../shared/types.js";

/**
 * Type definitions for the Right Sidebar Side Question Panel
 * (`apps/ui/src/ts/right-sidebar/main-content/side-question/types.ts`).
 */

/** Lifecycle state of a single Side Question turn. */
export type SideQuestionTurnStatus = "pending" | "streaming" | "completed" | "cancelled" | "error";

/** Single Q&A turn inside an ephemeral Side Question thread. */
export interface SideQuestionTurn {
  id: string;
  prompt: string;
  responseMarkdown: string;
  thinking: string;
  thinkingElapsedSecs?: number;
  status: SideQuestionTurnStatus;
  createdAtMs: number;
  contextExcerpt?: string;
}

/** Represents a Side Question conversation bound to a Right Sidebar tab. */
export interface SideQuestionThread {
  tabId: string;
  threadId: string;
  sessionId: string | null;
  mode: SessionMode;
  title: string;
  hasPrompted: boolean;
  turns: SideQuestionTurn[];
  draftText: string;
}

export interface SideChatSummary {
  thread_id: string;
  session_id: string | null;
  mode: SessionMode;
  title: string;
  updated_at_ms: number;
}

export interface SavedSideChat extends SideChatSummary {
  turns: {
    turn_id: string;
    prompt: string;
    response_markdown: string;
    thinking: string;
    thinking_elapsed_secs?: number;
    status: "completed" | "cancelled" | "error";
    created_at_ms: number;
    context_excerpt?: string;
  }[];
}

export interface SideQuestionDelta {
  thread_id: string;
  turn_id: string;
  kind: "text" | "thinking";
  delta: string;
}

/** Pure, DOM-free view model consumed by `sideQuestion.ts` and `secondTopbar.ts`. */
export interface SideQuestionDisplayModel {
  tabId: string;
  threadTitle: string;
  secondTopbarTitle: string;
  hasPrompted: boolean;
  turns: SideQuestionTurn[];
  draftText: string;
  canSend: boolean;
  pendingTurnId?: string;
  modelLabel: string;
  providerId: string;
  reasoningLabel: string;
  isVoiceListening: boolean;
}
