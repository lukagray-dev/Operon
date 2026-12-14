/**
 * Assistant Turn DOM Renderer & Footer Action Bar
 * (`apps/ui/src/ts/main-content/messages/asistant/assistant.ts`).
 *
 * Renders chronological assistant blocks (`WorkGroup`, live/finalized Markdown
 * `Text`, `AskQuestion` cards), grounded Research `Sources` strip, and the
 * 4-action footer (`Copy`, `Like`, `Dislike`, `Fork`, plus Operon brand logo & time).
 */

import { resolveAssetUrl } from "../../../shared/host.js";
import type { MessageFeedbackValue, SourceEntry } from "../../../shared/types.js";
import {
  copyTextToClipboard,
  liveMarkdownRenderer,
  renderMarkdownIntoElement,
} from "../markdown/markdown.js";
import { extractAssistantCopyText, formatMessageTimestamp } from "../shared/state.js";
import type { AskQuestionData, UiAssistantTurn } from "../shared/types.js";
import { createAskCardElement, resolveAskCardElement } from "./ask-card/ask-card.js";
import { createSourcesStripElement, highlightOrPreviewCitation } from "./sources-strip.js";
import type { ThinkingOrbRenderer } from "./thinking-orbs/orb-renderer.js";
import { renderWorkGroupElement, syncWorkGroupElement } from "./work-group/work-group.js";

export interface AssistantRenderCallbacks {
  sourcesByIndex: ReadonlyMap<number, SourceEntry>;
  isStreaming: boolean;
  getActiveOrb: () => ThinkingOrbRenderer | null;
  setActiveOrb: (orb: ThinkingOrbRenderer | null) => void;
  onToggleWorkGroup: (turnId: string, blockIdx: number) => void;
  onToggleWorkGroupItem: (turnId: string, blockIdx: number, itemIdx: number) => void;
  onAnswerAsk: (requestId: string, answer: string) => Promise<void>;
  onFeedback: (turn: UiAssistantTurn, next: MessageFeedbackValue) => Promise<void>;
  onFork: (turn: UiAssistantTurn) => Promise<void>;
}

/** Inserts a block element into an assistant row ordered by `data-block-index`. */
export function insertBlockInAssistantRow(
  row: HTMLElement,
  newEl: HTMLElement,
  blockIdx: number,
): void {
  newEl.setAttribute("data-block-index", String(blockIdx));
  const children = Array.from(row.children) as HTMLElement[];
  let insertBeforeEl: HTMLElement | null = null;

  for (const child of children) {
    const idxAttr = child.getAttribute("data-block-index");
    if (idxAttr !== null) {
      const idx = Number.parseInt(idxAttr, 10);
      if (idx > blockIdx) {
        insertBeforeEl = child;
        break;
      }
    } else if (
      child.classList.contains("assistant-sources-strip") ||
      child.classList.contains("assistant-controls-container")
    ) {
      insertBeforeEl = child;
      break;
    }
  }

  if (insertBeforeEl) {
    row.insertBefore(newEl, insertBeforeEl);
  } else {
    row.appendChild(newEl);
  }
}

/** Builds a full DOM row for an assistant conversation turn. */
export function createAssistantMessageElement(
  turn: UiAssistantTurn,
  callbacks: AssistantRenderCallbacks,
): HTMLElement {
  const row = document.createElement("div");
  row.className = "assistant-message-row";
  row.setAttribute("data-message-id", turn.id);

  turn.blocks.forEach((block, blockIdx) => {
    if (block.kind === "work_group") {
      if (block.data.items.length === 0 && !block.data.is_active) {
        return;
      }
      const { element: wgEl, orbRenderer } = renderWorkGroupElement(
        block.data,
        () => callbacks.onToggleWorkGroup(turn.id, blockIdx),
        (itemIdx) => callbacks.onToggleWorkGroupItem(turn.id, blockIdx, itemIdx),
        block.data.is_active ? callbacks.getActiveOrb() : null,
      );
      wgEl.setAttribute("data-block-index", String(blockIdx));
      if (orbRenderer && orbRenderer !== callbacks.getActiveOrb()) {
        callbacks.setActiveOrb(orbRenderer);
      }
      row.appendChild(wgEl);
      return;
    }

    if (block.kind === "text") {
      if (!block.text.trim()) {
        return;
      }
      const body = document.createElement("div");
      body.className = "assistant-message-body markdown-body";
      body.setAttribute("data-block-index", String(blockIdx));
      renderMarkdownIntoElement(body, block.text, {
        sourcesByIndex: callbacks.sourcesByIndex,
        onCitationClick: (sourceIdx) =>
          highlightOrPreviewCitation(row, sourceIdx, callbacks.sourcesByIndex),
      });
      row.appendChild(body);
      return;
    }

    if (block.kind === "ask") {
      const askEl = createAskCardElement(block.data, (answer) =>
        callbacks.onAnswerAsk(block.data.request_id, answer),
      );
      askEl.setAttribute("data-block-index", String(blockIdx));
      row.appendChild(askEl);
    }
  });

  if (!callbacks.isStreaming) {
    attachFinalControls(row, turn, callbacks);
  }

  return row;
}

/** Synchronizes streaming text into an assistant row at 60fps. */
export function updateAssistantStreamText(
  row: HTMLElement,
  blockIdx: number,
  fullText: string,
  sourcesByIndex: ReadonlyMap<number, SourceEntry>,
  onFrameComplete?: () => void,
): void {
  let body = row.querySelector<HTMLElement>(
    `[data-block-index="${blockIdx}"].assistant-message-body`,
  );
  if (!body) {
    body = document.createElement("div");
    body.className = "assistant-message-body markdown-body";
    insertBlockInAssistantRow(row, body, blockIdx);
  }

  liveMarkdownRenderer.queueStreamUpdate(
    body,
    fullText,
    {
      sourcesByIndex,
      onCitationClick: (sourceIdx) => highlightOrPreviewCitation(row, sourceIdx, sourcesByIndex),
    },
    onFrameComplete,
  );
}

/** Synchronizes a WorkGroup block inside an existing assistant row. */
export function updateAssistantWorkGroup(
  row: HTMLElement,
  turnId: string,
  blockIdx: number,
  turn: UiAssistantTurn,
  callbacks: AssistantRenderCallbacks,
): void {
  const block = turn.blocks[blockIdx];
  if (!block || block.kind !== "work_group") {
    return;
  }

  const existingWg = row.querySelector<HTMLElement>(
    `[data-block-index="${blockIdx}"].work-group-container`,
  );
  const { element: wgEl, orbRenderer } = syncWorkGroupElement(
    existingWg,
    block.data,
    () => callbacks.onToggleWorkGroup(turnId, blockIdx),
    (itemIdx) => callbacks.onToggleWorkGroupItem(turnId, blockIdx, itemIdx),
    block.data.is_active ? callbacks.getActiveOrb() : null,
  );
  wgEl.setAttribute("data-block-index", String(blockIdx));
  if (orbRenderer !== callbacks.getActiveOrb()) {
    callbacks.setActiveOrb(orbRenderer);
  }
  if (!existingWg) {
    insertBlockInAssistantRow(row, wgEl, blockIdx);
  }
}

/** Inserts an interactive `AskQuestion` card into an active assistant row. */
export function insertAssistantAskCard(
  row: HTMLElement,
  blockIdx: number,
  data: AskQuestionData,
  onAnswerAsk: (requestId: string, answer: string) => Promise<void>,
): void {
  const existing = row.querySelector(`[data-ask-id="${data.request_id}"]`);
  if (existing) {
    return;
  }
  const askEl = createAskCardElement(data, (answer) => onAnswerAsk(data.request_id, answer));
  insertBlockInAssistantRow(row, askEl, blockIdx);
}

/** Finalizes an assistant row once streaming completes (renders KaTeX + Action Bar). */
export function finalizeAssistantMessageRow(
  row: HTMLElement,
  turn: UiAssistantTurn,
  callbacks: AssistantRenderCallbacks,
): void {
  turn.blocks.forEach((block, blockIdx) => {
    if (block.kind === "work_group") {
      const existingWg = row.querySelector<HTMLElement>(
        `[data-block-index="${blockIdx}"].work-group-container`,
      );
      if (existingWg) {
        syncWorkGroupElement(
          existingWg,
          block.data,
          () => callbacks.onToggleWorkGroup(turn.id, blockIdx),
          (itemIdx) => callbacks.onToggleWorkGroupItem(turn.id, blockIdx, itemIdx),
          null,
        );
      }
    } else if (block.kind === "text") {
      const body = row.querySelector<HTMLElement>(
        `[data-block-index="${blockIdx}"].assistant-message-body`,
      );
      if (body) {
        liveMarkdownRenderer.finalizeStream(body, block.text, {
          sourcesByIndex: callbacks.sourcesByIndex,
          onCitationClick: (sourceIdx) =>
            highlightOrPreviewCitation(row, sourceIdx, callbacks.sourcesByIndex),
        });
      }
    } else if (block.kind === "ask") {
      const askEl = row.querySelector<HTMLElement>(`[data-ask-id="${block.data.request_id}"]`);
      if (askEl && block.data.is_answered && block.data.answer) {
        resolveAskCardElement(askEl, block.data.answer);
      }
    }
  });

  attachFinalControls(row, turn, callbacks);
}

function attachFinalControls(
  row: HTMLElement,
  turn: UiAssistantTurn,
  callbacks: AssistantRenderCallbacks,
): void {
  if (!row.querySelector(".assistant-sources-strip")) {
    const strip = createSourcesStripElement(turn.citedSourceIndices, callbacks.sourcesByIndex);
    if (strip) {
      row.appendChild(strip);
    }
  }

  if (!row.querySelector(".assistant-controls-container")) {
    row.appendChild(createAssistantActionBar(turn, callbacks));
  }
}

function createAssistantActionBar(
  turn: UiAssistantTurn,
  callbacks: AssistantRenderCallbacks,
): HTMLElement {
  const container = document.createElement("div");
  const hasRating = turn.feedback === "like" || turn.feedback === "dislike";
  container.className = `assistant-controls-container ${hasRating ? "has-active" : ""}`;

  const separator = document.createElement("div");
  separator.className = "assistant-separator-line";
  container.appendChild(separator);

  const bar = document.createElement("div");
  bar.className = "assistant-action-bar";

  const logoImg = document.createElement("img");
  logoImg.className = "assistant-brand-logo";
  logoImg.src = resolveAssetUrl("./assets/logo.svg");
  logoImg.alt = "Operon";
  bar.appendChild(logoImg);

  // 1. Copy
  const copyBtn = document.createElement("button");
  copyBtn.type = "button";
  copyBtn.className = "assistant-action-btn";
  copyBtn.setAttribute("aria-label", "Copy response");
  copyBtn.setAttribute("data-tooltip", "Copy response");

  const copyIcon = document.createElement("span");
  copyIcon.className = "ui-icon icon-asst-copy";
  copyIcon.setAttribute("aria-hidden", "true");
  copyBtn.appendChild(copyIcon);

  copyBtn.addEventListener("click", () => {
    const rawMarkdown = extractAssistantCopyText(turn);
    void copyTextToClipboard(rawMarkdown).then((ok) => {
      if (!ok) return;
      copyIcon.className = "ui-icon icon-asst-check";
      window.setTimeout(() => {
        copyIcon.className = "ui-icon icon-asst-copy";
      }, 2000);
    });
  });
  bar.appendChild(copyBtn);

  // 2. Like
  const likeBtn = document.createElement("button");
  likeBtn.type = "button";
  likeBtn.className = `assistant-action-btn ${turn.feedback === "like" ? "active" : ""}`;
  likeBtn.setAttribute("aria-label", "Good response");
  likeBtn.setAttribute("aria-pressed", String(turn.feedback === "like"));
  likeBtn.setAttribute("data-tooltip", "Good response");

  const likeIcon = document.createElement("span");
  likeIcon.className = "ui-icon icon-asst-like";
  likeIcon.setAttribute("aria-hidden", "true");
  likeBtn.appendChild(likeIcon);

  // 3. Dislike
  const dislikeBtn = document.createElement("button");
  dislikeBtn.type = "button";
  dislikeBtn.className = `assistant-action-btn ${turn.feedback === "dislike" ? "active" : ""}`;
  dislikeBtn.setAttribute("aria-label", "Bad response");
  dislikeBtn.setAttribute("aria-pressed", String(turn.feedback === "dislike"));
  dislikeBtn.setAttribute("data-tooltip", "Bad response");

  const dislikeIcon = document.createElement("span");
  dislikeIcon.className = "ui-icon icon-asst-dislike";
  dislikeIcon.setAttribute("aria-hidden", "true");
  dislikeBtn.appendChild(dislikeIcon);

  const syncFeedbackClasses = (fb: MessageFeedbackValue): void => {
    likeBtn.classList.toggle("active", fb === "like");
    likeBtn.setAttribute("aria-pressed", String(fb === "like"));
    dislikeBtn.classList.toggle("active", fb === "dislike");
    dislikeBtn.setAttribute("aria-pressed", String(fb === "dislike"));
    container.classList.toggle("has-active", fb === "like" || fb === "dislike");
  };

  likeBtn.addEventListener("click", () => {
    const next: MessageFeedbackValue = turn.feedback === "like" ? null : "like";
    syncFeedbackClasses(next);
    void callbacks.onFeedback(turn, next);
  });

  dislikeBtn.addEventListener("click", () => {
    const next: MessageFeedbackValue = turn.feedback === "dislike" ? null : "dislike";
    syncFeedbackClasses(next);
    void callbacks.onFeedback(turn, next);
  });

  bar.appendChild(likeBtn);
  bar.appendChild(dislikeBtn);

  // 4. Fork
  const forkBtn = document.createElement("button");
  forkBtn.type = "button";
  forkBtn.className = "assistant-action-btn";
  forkBtn.setAttribute("aria-label", "Fork conversation from this turn");
  forkBtn.setAttribute("data-tooltip", "Fork from this turn");

  const forkIcon = document.createElement("span");
  forkIcon.className = "ui-icon icon-asst-fork";
  forkIcon.setAttribute("aria-hidden", "true");
  forkBtn.appendChild(forkIcon);

  forkBtn.addEventListener("click", () => {
    void callbacks.onFork(turn);
  });
  bar.appendChild(forkBtn);

  // 5. Timestamp
  const timeText = formatMessageTimestamp(turn.timestamp);
  if (timeText) {
    const timeEl = document.createElement("span");
    timeEl.className = "assistant-time-text";
    timeEl.textContent = timeText;
    bar.appendChild(timeEl);
  }

  container.appendChild(bar);
  return container;
}
