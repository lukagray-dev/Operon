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
  status: SideQuestionTurnStatus;
  createdAtMs: number;
  contextExcerpt?: string;
}

/** Represents a Side Question conversation bound to a Right Sidebar tab. */
export interface SideQuestionThread {
  tabId: string;
  title: string;
  hasPrompted: boolean;
  turns: SideQuestionTurn[];
  draftText: string;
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
  modelLabel: string;
  providerId: string;
  reasoningLabel: string;
  isVoiceListening: boolean;
}
