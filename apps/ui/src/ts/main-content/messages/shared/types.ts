/**
 * Shared UI view-model types for conversation turns, interleaved blocks,
 * compaction dividers, interactive Ask cards, and permission prompts
 * (`apps/ui/src/ts/main-content/messages/shared/types.ts`).
 */

import type { MessageFeedbackValue, SourceEntry } from "../../../shared/types.js";
import type { WorkGroupData } from "../asistant/work-group/types.js";

export interface AskQuestionData {
  request_id: string;
  question: string;
  options: string[];
  answer?: string;
  is_answered: boolean;
  subagent_session_id?: string | null;
}

export interface CompactionPillData {
  tokens_before: number;
  tokens_after: number;
  summary: string;
  is_expanded: boolean;
}

export interface UserAttachmentBadge {
  media_id: string;
  mime_type: string;
  filename: string;
  size_bytes: number;
}

export type AssistantTurnBlock =
  | { kind: "work_group"; data: WorkGroupData }
  | { kind: "text"; text: string }
  | { kind: "ask"; data: AskQuestionData };

export interface UiUserTurn {
  kind: "user";
  id: string;
  timestamp: string;
  text: string;
  attachments: UserAttachmentBadge[];
}

export interface UiAssistantTurn {
  kind: "assistant";
  id: string;
  /** Canonical ID of the closing `role: "assistant"` message used for feedback/fork/rollback. */
  actionMessageId: string;
  timestamp: string;
  model?: string;
  feedback: MessageFeedbackValue;
  citedSourceIndices: number[];
  blocks: AssistantTurnBlock[];
}

export interface UiCompactionItem {
  kind: "compaction";
  id: string;
  timestamp: string;
  data: CompactionPillData;
}

export type UiConversationItem = UiUserTurn | UiAssistantTurn | UiCompactionItem;

export interface MessagesStateSnapshot {
  sessionId: string | null;
  isLoading: boolean;
  isReadOnly: boolean;
  streamingTurnId: string | null;
  items: UiConversationItem[];
  sources: SourceEntry[];
}
