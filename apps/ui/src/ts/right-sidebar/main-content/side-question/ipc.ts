/**
 * JSON-RPC 2.0 Transport Adapter for the Right Sidebar Side Question Panel
 * (`apps/ui/src/ts/right-sidebar/main-content/side-question/ipc.ts`).
 *
 * Strictly routes every ephemeral Side Question turn through `getRpc()`
 * (`docs/UI-ARCHITECTURE-AND-MOCKING.md`).
 */

import { getRpc } from "../../../shared/rpc.js";
import type { ReasoningEffort } from "../../../shared/types.js";

export interface SideQuestionSendResult {
  title: string;
  response_markdown: string;
}

/** Dispatches an off-thread Side Question turn through the shared JSON-RPC client. */
export async function sendSideQuestionIpc(params: {
  sessionId: string | null;
  prompt: string;
  provider: string;
  model: string;
  reasoning: ReasoningEffort;
  contextExcerpt?: string;
}): Promise<SideQuestionSendResult> {
  return getRpc().call<SideQuestionSendResult>("side_chat.send", {
    session_id: params.sessionId,
    prompt: params.prompt,
    provider: params.provider,
    model: params.model,
    reasoning: params.reasoning,
    context_excerpt: params.contextExcerpt,
  });
}
