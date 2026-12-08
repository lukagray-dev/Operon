/**
 * Context Compaction Divider Pill & Expandable Summary Card
 * (`apps/ui/src/ts/main-content/messages/asistant/compaction-pill.ts`).
 *
 * Displays `"Context compacted · 128.5k -> 14.2k (-89%)"` in the message timeline
 * while keeping full prior history scrollable per `docs/SYSTEM-PROMPT-AND-SESSIONS.md`.
 */

import { renderMarkdownIntoElement } from "../markdown/markdown.js";
import type { CompactionPillData } from "../shared/types.js";

function formatTokenCount(tokens: number): string {
  if (tokens >= 1_000_000) {
    const m = tokens / 1_000_000;
    return `${Number.isInteger(m) ? m : m.toFixed(1)}M`;
  }
  if (tokens >= 1_000) {
    const k = tokens / 1_000;
    return `${Number.isInteger(k) ? k : k.toFixed(1)}k`;
  }
  return String(tokens);
}

function buildSummaryCard(summary: string): HTMLElement {
  const card = document.createElement("div");
  card.className = "compaction-summary-card";

  const cardHeader = document.createElement("div");
  cardHeader.className = "compaction-summary-header";
  cardHeader.textContent = "Compacted Context Summary";

  const markdownBody = document.createElement("div");
  markdownBody.className = "compaction-summary-content markdown-body";
  renderMarkdownIntoElement(
    markdownBody,
    summary || "Context condensed into continuation checkpoint.",
    { renderMath: false },
  );

  card.appendChild(cardHeader);
  card.appendChild(markdownBody);
  return card;
}

/** Creates an expandable `"Context compacted"` divider pill element. */
export function renderCompactionElement(
  data: CompactionPillData,
  onToggle: () => void,
): HTMLElement {
  const container = document.createElement("div");
  container.className = `compaction-pill-container ${data.is_expanded ? "expanded" : ""}`;

  const header = document.createElement("button");
  header.type = "button";
  header.className = "compaction-pill-header";
  header.setAttribute("aria-expanded", String(data.is_expanded));
  header.setAttribute("data-tooltip", "View compacted conversation summary");

  const icon = document.createElement("span");
  icon.className = "ui-icon icon-compaction-pill";
  icon.setAttribute("aria-hidden", "true");
  header.appendChild(icon);

  const textSpan = document.createElement("span");
  textSpan.className = "compaction-pill-text";
  if (data.tokens_before > 0 && data.tokens_after > 0) {
    textSpan.textContent = `Context compacted · ${formatTokenCount(data.tokens_before)} → ${formatTokenCount(data.tokens_after)}`;
  } else {
    textSpan.textContent = "Context compacted";
  }
  header.appendChild(textSpan);

  const savedTokens = Math.max(0, data.tokens_before - data.tokens_after);
  const savedPct =
    data.tokens_before > 0 ? Math.round((savedTokens / data.tokens_before) * 100) : 0;
  if (savedPct > 0) {
    const badge = document.createElement("span");
    badge.className = "compaction-saved-badge";
    badge.textContent = `-${savedPct}%`;
    header.appendChild(badge);
  }

  const chevron = document.createElement("span");
  chevron.className = `ui-icon icon-compaction-chevron ${data.is_expanded ? "expanded" : ""}`;
  chevron.setAttribute("aria-hidden", "true");
  header.appendChild(chevron);

  header.addEventListener("click", (e) => {
    e.stopPropagation();
    onToggle();
  });
  container.appendChild(header);

  const body = document.createElement("div");
  body.className = `compaction-pill-body ${data.is_expanded ? "expanded" : ""}`;
  if (data.is_expanded) {
    body.appendChild(buildSummaryCard(data.summary));
  }
  container.appendChild(body);
  return container;
}

/** Synchronizes expansion state of an existing compaction pill in-place. */
export function syncCompactionElement(existingEl: HTMLElement, data: CompactionPillData): void {
  const expanded = Boolean(data.is_expanded);
  existingEl.classList.toggle("expanded", expanded);

  const header = existingEl.querySelector(".compaction-pill-header");
  header?.setAttribute("aria-expanded", String(expanded));

  const chevron = existingEl.querySelector(".compaction-pill-chevron");
  chevron?.classList.toggle("expanded", expanded);

  let body = existingEl.querySelector(".compaction-pill-body") as HTMLElement | null;
  if (!body) {
    body = document.createElement("div");
    body.className = "compaction-pill-body";
    existingEl.appendChild(body);
  }
  body.classList.toggle("expanded", expanded);

  if (expanded) {
    if (!body.querySelector(".compaction-summary-card")) {
      body.replaceChildren(buildSummaryCard(data.summary));
    }
  } else {
    body.replaceChildren();
  }
}
