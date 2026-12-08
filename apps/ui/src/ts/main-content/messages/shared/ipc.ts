/**
 * JSON-RPC 2.0 adapter for Main Content Messages, Feedback, Rollback, Fork,
 * Clarification (`ask.respond`), and Tool Approval (`approval.respond`)
 * (`apps/ui/src/ts/main-content/messages/shared/ipc.ts`).
 */

import { getRpc } from "../../../shared/rpc.js";
import type {
  ApprovalDecision,
  MessageFeedbackValue,
  RpcOkResult,
  SessionBundle,
  SessionCreateResult,
  SessionFeedbackResult,
  SessionGetResult,
  SessionSendParams,
  SessionSendResult,
  SessionSummary,
} from "../../../shared/types.js";

/** Loads a full `<session-id>.json` (or `sub_<ULID>.json`) bundle via `session.get`. */
export async function loadSessionBundleIpc(sessionId: string): Promise<SessionBundle> {
  const res = await getRpc().call<SessionGetResult>("session.get", {
    session_id: sessionId,
  });
  return res.session;
}

/** Updates mutually exclusive `like` / `dislike` / `null` feedback on an assistant message. */
export async function setMessageFeedbackIpc(
  sessionId: string,
  messageId: string,
  feedback: MessageFeedbackValue,
): Promise<SessionFeedbackResult> {
  return getRpc().call<SessionFeedbackResult>("session.feedback", {
    session_id: sessionId,
    message_id: messageId,
    feedback,
  });
}

/** Forks a new sibling session starting immediately after `messageId`. */
export async function forkSessionAtMessageIpc(
  sessionId: string,
  messageId: string,
): Promise<SessionSummary> {
  const res = await getRpc().call<SessionCreateResult>("session.fork", {
    session_id: sessionId,
    message_id: messageId,
  });
  return res.session;
}

/** Truncates `session.messages` prior to `messageId` (used when editing and resending a prompt). */
export async function rollbackSessionIpc(
  sessionId: string,
  messageId: string,
  inclusive = false,
): Promise<SessionBundle> {
  const res = await getRpc().call<SessionGetResult>("session.rollback", {
    session_id: sessionId,
    message_id: messageId,
    inclusive,
  });
  return res.session;
}

/** Re-dispatches an edited user prompt after `session.rollback`. */
export async function resendPromptIpc(params: SessionSendParams): Promise<SessionSendResult> {
  return getRpc().call<SessionSendResult>(
    "session.send",
    params as unknown as Record<string, unknown>,
  );
}

/** Delivers the user's answer to a suspended `ask_question` tool prompt. */
export async function respondToAskIpc(
  sessionId: string,
  requestId: string,
  answer: string,
): Promise<void> {
  await getRpc().call<RpcOkResult>("ask.respond", {
    session_id: sessionId,
    request_id: requestId,
    answer,
  });
}

/** Delivers an approval decision (`allow`, `deny`, `allow_once`, `allow_and_add`). */
export async function respondToApprovalIpc(
  sessionId: string,
  requestId: string,
  decision: ApprovalDecision,
): Promise<void> {
  await getRpc().call<RpcOkResult>("approval.respond", {
    session_id: sessionId,
    request_id: requestId,
    decision,
  });
}
