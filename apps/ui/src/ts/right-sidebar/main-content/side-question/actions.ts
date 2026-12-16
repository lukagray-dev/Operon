/** Keep thread identity independent of the visible tab and its parent composer. */
import { showConfirmDialog } from "../../../shared/dialog.js";
import { appState } from "../../../shared/state.js";
import { rightSidebarState } from "../../state.js";
import { forgetSideChat, loadSideChatArchive, rememberSideChat } from "./archive.js";
import {
  cancelSideQuestionIpc,
  deleteSideChatIpc,
  getSideChatIpc,
  sendSideQuestionIpc,
  subscribeSideQuestionIpc,
} from "./ipc.js";
import { isSideTurnActive, sideQuestionState } from "./state.js";
import type { SideChatSummary, SideQuestionDelta } from "./types.js";

type Submitted = NonNullable<ReturnType<typeof sideQuestionState.submitPrompt>>;
const deltas: SideQuestionDelta[] = [];
let frame: number | undefined;

function flushDeltas(): void {
  if (frame !== undefined) cancelAnimationFrame(frame);
  frame = undefined;
  if (deltas.length) sideQuestionState.applyDeltas(deltas.splice(0));
}

export function initSideChats(): void {
  subscribeSideQuestionIpc((event) => {
    if (!sideQuestionState.hasThread(event.thread_id)) return;
    deltas.push(event);
    if (frame === undefined) frame = requestAnimationFrame(flushDeltas);
  });
  void loadSideChatArchive().catch((error) =>
    console.warn("[Side Chats] Could not load history", error),
  );
}

export function dispatchSideQuestionTurn(tabId: string, submitted: Submitted): void {
  const thread = sideQuestionState.getThread(tabId);
  if (!thread) return;
  rightSidebarState.updateTabTitle(tabId, submitted.threadTitle);
  const selected = appState.getSelectedModel(thread.mode);
  const turnId = submitted.turn.id;
  const summary = {
    thread_id: thread.threadId,
    session_id: thread.sessionId,
    mode: thread.mode,
    title: thread.title,
    updated_at_ms: Date.now(),
  };
  const started = sendSideQuestionIpc({
    sessionId: thread.sessionId,
    threadId: thread.threadId,
    turnId,
    mode: thread.mode,
    prompt: submitted.turn.prompt,
    provider: selected.provider,
    model: selected.model,
    reasoning: selected.reasoning,
    contextExcerpt: submitted.turn.contextExcerpt,
  });
  rememberSideChat(summary);
  void started
    .then((result) => {
      flushDeltas();
      if (result.cancelled) sideQuestionState.cancelTurn(tabId, turnId);
      else sideQuestionState.completeTurn(tabId, turnId, result.response_markdown);
    })
    .catch((error) => {
      flushDeltas();
      sideQuestionState.failTurn(tabId, turnId, String(error));
    })
    .finally(() => {
      // Tabs can close freely while a reply streams. Only explicit deletion
      // removes the thread from state, including if it raced initial admission.
      if (!sideQuestionState.getThread(tabId)) {
        void deleteSideChatIpc(thread.threadId).catch(() => {});
      } else {
        rememberSideChat({ ...summary, updated_at_ms: Date.now() });
      }
    });
}

export function submitSideQuestion(tabId: string, prompt: string): void {
  const submitted = sideQuestionState.submitPrompt(tabId, prompt);
  if (submitted) dispatchSideQuestionTurn(tabId, submitted);
}

export function openSideQuestion(prompt: string): void {
  const tab = rightSidebarState.openTab({ kind: "side-chat", forceNew: true });
  appState.setRightSidebarOpen(true);
  if (prompt) submitSideQuestion(tab.id, prompt);
  document.getElementById("side-question-textarea")?.focus();
}

export async function openSavedSideChat(summary: SideChatSummary): Promise<void> {
  try {
    if (!sideQuestionState.getThread(summary.thread_id)) {
      const { chat } = await getSideChatIpc(summary.thread_id);
      sideQuestionState.restore(chat);
    }
    rightSidebarState.openTab({
      kind: "side-chat",
      sideChatId: summary.thread_id,
      title: summary.title,
    });
    appState.setRightSidebarOpen(true);
  } catch (error) {
    void showConfirmDialog({
      title: "Could not open Side Chat",
      message: String(error),
      confirmText: "Close",
      hideCancel: true,
    });
  }
}

export function cancelSideQuestion(tabId: string): void {
  const thread = sideQuestionState.getThread(tabId);
  const turn = thread?.turns.find(isSideTurnActive);
  if (!thread || !turn) return;
  void cancelSideQuestionIpc(thread.threadId, turn.id).catch((error) => {
    sideQuestionState.failTurn(tabId, turn.id, String(error));
  });
}

export async function deleteSideQuestion(tabId: string): Promise<void> {
  const thread = sideQuestionState.getThread(tabId);
  if (thread?.turns.length) {
    const confirmed = await showConfirmDialog({
      title: "Delete Side Chat?",
      message: `Permanently delete “${thread.title}”?`,
      confirmText: "Delete",
      isDanger: true,
      icon: "trash",
    });
    if (!confirmed) return;
    try {
      await deleteSideChatIpc(thread.threadId);
    } catch (error) {
      void showConfirmDialog({
        title: "Could not delete Side Chat",
        message: String(error),
        confirmText: "Close",
        hideCancel: true,
      });
      return;
    }
    forgetSideChat(thread.threadId);
  }
  sideQuestionState.removeThread(tabId);
  rightSidebarState.closeTab(tabId);
}
