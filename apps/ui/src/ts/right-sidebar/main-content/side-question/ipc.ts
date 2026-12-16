/**
 * JSON-RPC 2.0 Transport Adapter for the Right Sidebar Side Question Panel
 * (`apps/ui/src/ts/right-sidebar/main-content/side-question/ipc.ts`).
 *
 * Strictly routes every ephemeral Side Question turn through `getRpc()`
 * (`docs/UI-ARCHITECTURE-AND-MOCKING.md`).
 */

import { getRpc } from "../../../shared/rpc.js";
import type { ReasoningEffort, SessionMode } from "../../../shared/types.js";
import type { SavedSideChat, SideChatSummary, SideQuestionDelta } from "./types.js";

export interface SideQuestionSendResult {
  response_markdown: string;
  cancelled: boolean;
}

/** Dispatches an off-thread Side Question turn through the shared JSON-RPC client. */
export async function sendSideQuestionIpc(params: {
  sessionId: string | null;
  threadId: string;
  turnId: string;
  mode: SessionMode;
  prompt: string;
  provider: string;
  model: string;
  reasoning: ReasoningEffort;
  contextExcerpt?: string;
}): Promise<SideQuestionSendResult> {
  return getRpc().call<SideQuestionSendResult>("side_chat.send", {
    session_id: params.sessionId,
    thread_id: params.threadId,
    turn_id: params.turnId,
    mode: params.mode,
    prompt: params.prompt,
    provider: params.provider,
    model: params.model,
    reasoning: params.reasoning,
    context_excerpt: params.contextExcerpt,
  });
}

export function cancelSideQuestionIpc(threadId: string, turnId: string) {
  return getRpc().call<{ ok: boolean }>("side_chat.cancel", {
    thread_id: threadId,
    turn_id: turnId,
  });
}

export function listSideChatsIpc() {
  return getRpc().call<{ chats: SideChatSummary[] }>("side_chat.list");
}

export function getSideChatIpc(threadId: string) {
  return getRpc().call<{ chat: SavedSideChat }>("side_chat.get", { thread_id: threadId });
}

export function deleteSideChatIpc(threadId: string) {
  return getRpc().call<{ ok: boolean }>("side_chat.delete", { thread_id: threadId });
}

export function subscribeSideQuestionIpc(onDelta: (event: SideQuestionDelta) => void) {
  return getRpc().onNotification("side_chat.delta", onDelta);
}
