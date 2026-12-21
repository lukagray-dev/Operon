/**
 * Cross-Surface Main Content Messages Controller
 * (`apps/ui/src/ts/main-content/messages/messages.ts`).
 *
 * Coordinates `#messages-list` inside `#main-messages-area` across Desktop,
 * Mobile, VS Code, and Chrome:
 * - Hydrates full `SessionBundle` transcripts via `session.get`.
 * - Routes live `session.event` notifications to `messagesState` and updates
 *   `WorkGroup`, Markdown `Text`, `AskQuestion`, `Compaction`, and `Approval` DOM
 *   elements in-place with 60fps `requestAnimationFrame` batching.
 * - Handles `Copy`, inline prompt edits through `session.send`,
 *   `Like`/`Dislike` (`session.feedback`), and `Fork` (`session.fork`).
 */

import { refreshSidebarContent } from "../../left-sidebar/sidebar.js";
import { showConfirmDialog } from "../../shared/dialog.js";
import { notifyResponseComplete } from "../../shared/notifications.js";
import { getRpc } from "../../shared/rpc.js";
import { appState } from "../../shared/state.js";
import type {
  HostKind,
  SessionEventNotification,
  StorageChangedNotification,
} from "../../shared/types.js";
import {
  clearApprovalForSession,
  handleApprovalPromptEvent,
  renderPendingApprovalForSession,
} from "../permission/permission.js";
import {
  createAssistantMessageElement,
  finalizeAssistantMessageRow,
  insertAssistantAskCard,
  updateAssistantStreamText,
  updateAssistantWorkGroup,
  type AssistantRenderCallbacks,
} from "./asistant/assistant.js";
import { renderCompactionElement, syncCompactionElement } from "./asistant/compaction-pill.js";
import type { ThinkingOrbRenderer } from "./asistant/thinking-orbs/orb-renderer.js";
import { liveMarkdownRenderer } from "./markdown/markdown.js";
import {
  forkSessionAtMessageIpc,
  loadSessionBundleIpc,
  resendPromptIpc,
  respondToAskIpc,
  setMessageFeedbackIpc,
} from "./shared/ipc.js";
import { messagesState } from "./shared/state.js";
import type { UiAssistantTurn, UiConversationItem, UiUserTurn } from "./shared/types.js";
import { createUserMessageElement } from "./user/user.js";

let activeOrbRenderer: ThinkingOrbRenderer | null = null;
let userIsScrolledUp = false;
let sessionLoadGeneration = 0;
let currentLoadedSessionId: string | null = null;
let lastPromptDispatchTime = 0;

function cleanupActiveOrb(): void {
  if (activeOrbRenderer) {
    activeOrbRenderer.destroy();
    activeOrbRenderer = null;
  }
}

function getMessageRowElement(messageId: string): HTMLElement | null {
  const rows = document.querySelectorAll<HTMLElement>(
    `#messages-list [data-message-id="${messageId}"]`,
  );
  return rows.length > 0 ? rows[rows.length - 1] : null;
}

let scrollTopBtnEl: HTMLButtonElement | null = null;
let scrollBottomBtnEl: HTMLButtonElement | null = null;

function updateScrollNavButtons(): void {
  const viewport = document.getElementById("main-messages-area");
  if (!viewport) return;

  const isScrollable = viewport.scrollHeight > viewport.clientHeight + 48;
  const distanceFromBottom = viewport.scrollHeight - viewport.scrollTop - viewport.clientHeight;

  if (scrollTopBtnEl) {
    scrollTopBtnEl.hidden = !isScrollable || viewport.scrollTop <= 80;
  }
  if (scrollBottomBtnEl) {
    scrollBottomBtnEl.hidden = !isScrollable || distanceFromBottom <= 80;
  }
}

function setupScrollTracking(): void {
  const viewport = document.getElementById("main-messages-area");
  const stage =
    document.getElementById("main-conversation-column") ??
    document.getElementById("main-workspace-stage");
  if (!viewport) return;

  if (stage) {
    if (!document.getElementById("btn-scroll-top")) {
      const topBtn = document.createElement("button");
      topBtn.id = "btn-scroll-top";
      topBtn.type = "button";
      topBtn.className = "messages-scroll-nav-btn messages-scroll-nav-btn--top";
      topBtn.setAttribute("aria-label", "Scroll to top");
      topBtn.setAttribute("data-tooltip", "Scroll to top");
      topBtn.hidden = true;
      const upIcon = document.createElement("span");
      upIcon.className = "ui-icon icon-messages-arrow-up";
      upIcon.setAttribute("aria-hidden", "true");
      topBtn.appendChild(upIcon);
      topBtn.addEventListener("click", () => {
        viewport.scrollTo({ top: 0, behavior: "smooth" });
      });
      stage.appendChild(topBtn);
      scrollTopBtnEl = topBtn;
    }

    if (!document.getElementById("btn-scroll-bottom")) {
      const bottomBtn = document.createElement("button");
      bottomBtn.id = "btn-scroll-bottom";
      bottomBtn.type = "button";
      bottomBtn.className = "messages-scroll-nav-btn messages-scroll-nav-btn--bottom";
      bottomBtn.setAttribute("aria-label", "Scroll to bottom");
      bottomBtn.setAttribute("data-tooltip", "Scroll to bottom");
      bottomBtn.hidden = true;
      const downIcon = document.createElement("span");
      downIcon.className = "ui-icon icon-messages-arrow-down";
      downIcon.setAttribute("aria-hidden", "true");
      bottomBtn.appendChild(downIcon);
      bottomBtn.addEventListener("click", () => {
        userIsScrolledUp = false;
        viewport.scrollTo({ top: viewport.scrollHeight, behavior: "smooth" });
      });
      stage.appendChild(bottomBtn);
      scrollBottomBtnEl = bottomBtn;
    }
  }

  viewport.addEventListener(
    "scroll",
    () => {
      const distanceFromBottom = viewport.scrollHeight - viewport.scrollTop - viewport.clientHeight;
      userIsScrolledUp = distanceFromBottom > 36;
      updateScrollNavButtons();
    },
    { passive: true },
  );

  viewport.addEventListener(
    "mouseenter",
    (event) => {
      const target = event.target as HTMLElement | null;
      if (target?.closest(".tool-detail-body")) {
        userIsScrolledUp = true;
      }
    },
    true,
  );
}

/** Scrolls `#main-messages-area` smoothly to bottom unless user scrolled up. */
export function smartAutoScroll(force = false): void {
  const viewport = document.getElementById("main-messages-area");
  if (!viewport) return;

  if (force) {
    userIsScrolledUp = false;
    viewport.scrollTop = viewport.scrollHeight;
    updateScrollNavButtons();
    return;
  }

  if (!appState.getBehaviorPreferences().autoScrollStream) {
    return;
  }

  if (userIsScrolledUp || viewport.querySelector(".tool-detail-body:hover")) {
    return;
  }

  const nearBottom = viewport.scrollHeight - viewport.scrollTop - viewport.clientHeight <= 80;
  if (nearBottom) {
    viewport.scrollTop = viewport.scrollHeight;
  }
}

function buildAssistantCallbacks(isStreaming: boolean): AssistantRenderCallbacks {
  const sourcesByIndex = messagesState.getSourceMap();
  return {
    sourcesByIndex,
    isStreaming,
    getActiveOrb: () => activeOrbRenderer,
    setActiveOrb: (nextOrb) => {
      if (activeOrbRenderer && activeOrbRenderer !== nextOrb) {
        activeOrbRenderer.destroy();
      }
      activeOrbRenderer = nextOrb;
    },
    onToggleWorkGroup: (turnId, blockIdx) => {
      messagesState.toggleWorkGroupExpanded(turnId, blockIdx);
    },
    onToggleWorkGroupItem: (turnId, blockIdx, itemIdx) => {
      messagesState.toggleWorkGroupItemExpanded(turnId, blockIdx, itemIdx);
    },
    onAnswerAsk: async (requestId, answer) => {
      const sessionId = appState.getActiveSessionId();
      if (!sessionId) return;
      await respondToAskIpc(sessionId, requestId, answer);
      messagesState.resolveAskQuestion(requestId, answer);
    },
    onFeedback: async (turn, nextFeedback) => {
      const sessionId = appState.getActiveSessionId();
      if (!sessionId) return;
      messagesState.setTurnFeedback(turn.id, nextFeedback);
      try {
        await setMessageFeedbackIpc(sessionId, turn.actionMessageId, nextFeedback);
      } catch (err) {
        console.warn("[Messages] Failed to save feedback:", err);
      }
    },
    onFork: async (turn) => {
      const sessionId = appState.getActiveSessionId();
      if (!sessionId) return;
      const confirmed = await showConfirmDialog({
        title: "Fork Conversation",
        message: "Branch this conversation from this response into a new sibling session?",
        confirmText: "Fork",
        cancelText: "Cancel",
        icon: "info",
      });
      if (!confirmed) return;

      try {
        const forked = await forkSessionAtMessageIpc(sessionId, turn.actionMessageId);
        await refreshSidebarContent();
        appState.setActiveMode(forked.mode);
        appState.selectSession(forked.id, forked.workspace_dir);
      } catch (err) {
        console.warn("[Messages] Fork failed:", err);
      }
    },
  };
}

// The first stream event follows the committed replacement; keep the
// existing transcript visible if validation in the runner fails before then.
const pendingPromptEdits = new Map<
  string,
  {
    messageId: string;
    text: string;
    attachments: UiUserTurn["attachments"];
  }
>();

function renderItemElement(item: UiConversationItem): HTMLElement {
  if (item.kind === "user") {
    return createUserMessageElement(item, {
      isReadOnly: messagesState.getIsReadOnly() || item.id.startsWith("user_opt_"),
      sessionId: messagesState.getSessionId(),
      onEditSubmit: async (messageId, updatedText, retainedIds, added) => {
        const sessionId = messagesState.getSessionId();
        if (!sessionId || appState.getActiveSessionId() !== sessionId) {
          throw new Error("The active session has changed.");
        }
        if (
          appState.getActiveStreamingSessionId() === sessionId ||
          pendingPromptEdits.has(sessionId)
        ) {
          throw new Error("Finish the active turn before editing.");
        }
        const model = appState.getSelectedModel(appState.getActiveMode());
        lastPromptDispatchTime = Date.now();
        pendingPromptEdits.set(sessionId, {
          messageId,
          text: updatedText,
          attachments: [
            ...item.attachments.filter((attachment) => retainedIds.includes(attachment.media_id)),
            ...added.map((attachment, i) => ({ ...attachment, media_id: `med_opt_${i}` })),
          ],
        });
        appState.setActiveStreamingSessionId(sessionId);
        try {
          await resendPromptIpc({
            session_id: sessionId,
            text: updatedText,
            attachments: added,
            edit: { message_id: messageId, retained_media_ids: retainedIds },
            provider: model.provider,
            model: model.model,
            reasoning_effort: model.reasoning,
            auto_approve: appState.getAutoApprove(),
          });
        } catch (error) {
          pendingPromptEdits.delete(sessionId);
          if (appState.getActiveStreamingSessionId() === sessionId) {
            appState.setActiveStreamingSessionId(null);
          }
          throw error;
        }
      },
    });
  }

  if (item.kind === "compaction") {
    const el = renderCompactionElement(item.data, () => {
      const next = messagesState.toggleCompactionExpanded(item.id);
      if (next) {
        syncCompactionElement(el, next);
      }
    });
    el.setAttribute("data-message-id", item.id);
    return el;
  }

  const isStreaming = messagesState.getStreamingTurnId() === item.id;
  return createAssistantMessageElement(item, buildAssistantCallbacks(isStreaming));
}

function renderAllMessages(): void {
  const listEl = document.getElementById("messages-list");
  if (!listEl) return;

  cleanupActiveOrb();
  liveMarkdownRenderer.clearAll();
  listEl.replaceChildren();

  const items = messagesState.getItems();
  if (items.length === 0) {
    listEl.hidden = true;
    return;
  }

  listEl.hidden = false;

  if (messagesState.getIsReadOnly()) {
    const banner = document.createElement("div");
    banner.className = "connector-readonly-banner";
    banner.textContent =
      "Connector session (read-only transcript synced from external MCP connector)";
    listEl.appendChild(banner);
  }

  for (const item of items) {
    listEl.appendChild(renderItemElement(item));
  }

  const spacer = document.createElement("div");
  spacer.className = "messages-bottom-spacer";
  listEl.appendChild(spacer);

  smartAutoScroll(true);
}

function syncIncrementalMessages(): void {
  const listEl = document.getElementById("messages-list");
  if (!listEl) return;

  const items = messagesState.getItems();
  if (items.length === 0) {
    listEl.hidden = true;
    listEl.replaceChildren();
    return;
  }

  listEl.hidden = false;
  const existingRows = listEl.querySelectorAll<HTMLElement>("[data-message-id]");
  // Incremental appending is safe only when the existing rows match the transcript prefix.
  if (
    existingRows.length === 0 ||
    Array.from(existingRows).some((row, i) => row.dataset.messageId !== items[i]?.id)
  ) {
    renderAllMessages();
    return;
  }

  if (existingRows.length < items.length) {
    listEl.querySelector(".messages-bottom-spacer")?.remove();
    for (let i = existingRows.length; i < items.length; i += 1) {
      listEl.appendChild(renderItemElement(items[i]));
    }
    const spacer = document.createElement("div");
    spacer.className = "messages-bottom-spacer";
    listEl.appendChild(spacer);
    smartAutoScroll();
  }
}

/** Loads and hydrates `sessionId` from `session.get`. */
export async function refreshSessionMessages(sessionId: string): Promise<void> {
  const generation = ++sessionLoadGeneration;
  messagesState.setIsLoading(true);
  cleanupActiveOrb();
  try {
    const bundle = await loadSessionBundleIpc(sessionId);
    if (generation !== sessionLoadGeneration || appState.getActiveSessionId() !== sessionId) {
      return;
    }
    // Never overwrite an active optimistic/streaming turn with a stale snapshot from disk/RPC.
    if (
      appState.getActiveStreamingSessionId() === sessionId &&
      messagesState.getStreamingTurnId() !== null
    ) {
      return;
    }
    messagesState.loadBundle(bundle);
    renderPendingApprovalForSession(sessionId);
  } catch (err) {
    console.warn("[Messages] Failed to load session bundle:", err);
  } finally {
    if (generation === sessionLoadGeneration) messagesState.setIsLoading(false);
  }
}

/** Initializes the cross-surface Messages controller inside `#main-messages-area`. */
export function initMessages(_host: HostKind): void {
  setupScrollTracking();

  messagesState.onFullReset(() => {
    renderAllMessages();
  });

  messagesState.subscribe(() => {
    syncIncrementalMessages();
  });

  messagesState.onStreamText((turnId, blockIdx, fullBlockText) => {
    const row = getMessageRowElement(turnId);
    if (!row) {
      syncIncrementalMessages();
      return;
    }
    updateAssistantStreamText(row, blockIdx, fullBlockText, messagesState.getSourceMap(), () => {
      smartAutoScroll();
    });
  });

  messagesState.onStreamWorkGroup((turnId, blockIdx) => {
    const row = getMessageRowElement(turnId);
    const turn = messagesState.getAssistantTurnById(turnId);
    if (!row || !turn) {
      syncIncrementalMessages();
      return;
    }
    updateAssistantWorkGroup(row, turnId, blockIdx, turn, buildAssistantCallbacks(true));
    smartAutoScroll();
  });

  messagesState.onStreamAsk((turnId, blockIdx, askData) => {
    cleanupActiveOrb();
    const row = getMessageRowElement(turnId);
    if (!row) {
      syncIncrementalMessages();
      return;
    }
    insertAssistantAskCard(row, blockIdx, askData, async (requestId, answer) => {
      const sessionId = appState.getActiveSessionId();
      if (!sessionId) return;
      await respondToAskIpc(sessionId, requestId, answer);
      messagesState.resolveAskQuestion(requestId, answer);
    });
    smartAutoScroll(true);
  });

  messagesState.onStreamCompaction(() => {
    syncIncrementalMessages();
    smartAutoScroll(true);
  });

  messagesState.onStreamFinished((turnId) => {
    cleanupActiveOrb();
    const row = getMessageRowElement(turnId);
    const turn = messagesState.getAssistantTurnById(turnId);
    if (row && turn) {
      finalizeAssistantMessageRow(row, turn, buildAssistantCallbacks(false));
      smartAutoScroll();
    }
  });

  // React to active session selection changes.
  appState.subscribe((snapshot) => {
    const nextSessionId = snapshot.activeSessionId;

    // Detect when input.ts starts streaming on an existing session without optimistic insert.
    if (
      snapshot.activeStreamingSessionId &&
      snapshot.activeStreamingSessionId === nextSessionId &&
      messagesState.getStreamingTurnId() === null &&
      Date.now() - lastPromptDispatchTime > 150
    ) {
      // Ensure the user's just-submitted prompt is reflected cleanly if triggered via input.ts.
      const existingInput = document.getElementById(
        "prompt-textarea",
      ) as HTMLTextAreaElement | null;
      const pendingText = existingInput?.dataset.lastSubmittedText ?? "";
      if (pendingText) {
        delete existingInput!.dataset.lastSubmittedText;
        messagesState.startOptimisticTurn(nextSessionId, pendingText);
      }
    }

    if (nextSessionId === currentLoadedSessionId) {
      renderPendingApprovalForSession(nextSessionId);
      return;
    }

    currentLoadedSessionId = nextSessionId;
    liveMarkdownRenderer.clearAll();
    cleanupActiveOrb();

    if (!nextSessionId) {
      messagesState.clear();
      renderPendingApprovalForSession(null);
      return;
    }

    void refreshSessionMessages(nextSessionId);
  });

  // Listen to streaming `session.event` notifications.
  const rpc = getRpc();
  rpc.onNotification<SessionEventNotification>("session.event", (payload) => {
    const { session_id, event } = payload;

    if (event.type === "ApprovalRequired") {
      handleApprovalPromptEvent(
        session_id,
        "tool_approval",
        event.request_id,
        event.tool,
        event.path ?? null,
        event.reason,
        event.args_json,
      );
      return;
    }

    if (event.type === "OutOfBoundsDirPrompt") {
      handleApprovalPromptEvent(
        session_id,
        "oob_directory",
        event.request_id,
        event.tool,
        event.path,
        event.reason,
        event.args_json,
      );
      return;
    }

    if (event.type === "Done" || event.type === "Cancelled" || event.type === "Error") {
      clearApprovalForSession(session_id);
    }

    if (event.type === "Done") {
      notifyResponseComplete();
    }

    const edit = pendingPromptEdits.get(session_id);
    if (edit) pendingPromptEdits.delete(session_id);
    if (appState.getActiveSessionId() === session_id) {
      if (edit && !["Error", "Done", "Cancelled"].includes(event.type)) {
        messagesState.startOptimisticEdit(session_id, edit.messageId, edit.text, edit.attachments);
      }
      messagesState.applySessionEvent(session_id, event);
      if (event.type === "Done" || event.type === "Cancelled") {
        // Hydrate persisted `sources`, `cited_source_indices`, and real `msg_<ULID>` IDs
        // immediately on completion (even on Mobile or if watcher fired mid-stream).
        void refreshSessionMessages(session_id);
      }
    }
  });

  // Hot-reload session transcript when background changes arrive while idle.
  rpc.onNotification<StorageChangedNotification>("storage.changed", (payload) => {
    if (!payload.scopes.includes("session")) {
      return;
    }
    const activeId = appState.getActiveSessionId();
    if (!activeId) return;
    if (
      appState.getActiveStreamingSessionId() === activeId ||
      messagesState.getStreamingTurnId() !== null
    ) {
      return;
    }
    void refreshSessionMessages(activeId);
  });

  // Hydrate initial session if one was pre-selected on boot.
  const initialId = appState.getActiveSessionId();
  if (initialId) {
    currentLoadedSessionId = initialId;
    void refreshSessionMessages(initialId);
  }
}

/**
 * Helper invoked by Input Panel right before sending so the user message renders
 * in Markdown immediately at submit time (not inside the input textarea).
 */
export function notifyUserPromptSubmitted(
  sessionId: string,
  text: string,
  attachments: Array<{ filename: string; mime_type: string; size_bytes: number }> = [],
): void {
  lastPromptDispatchTime = Date.now();
  // A history request started during session selection may resolve with an empty bundle.
  sessionLoadGeneration += 1;
  messagesState.setIsLoading(false);
  currentLoadedSessionId = sessionId;
  messagesState.startOptimisticTurn(
    sessionId,
    text,
    attachments.map((att, idx) => ({
      media_id: `med_opt_${idx}`,
      mime_type: att.mime_type,
      filename: att.filename,
      size_bytes: att.size_bytes,
    })),
  );
  smartAutoScroll(true);
}

export type { UiAssistantTurn };
