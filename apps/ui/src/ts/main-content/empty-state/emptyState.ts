/** Renders the current local day?s quote on the main empty state. */
import { sidebarState } from "../../left-sidebar/state.js";
import { appState } from "../../shared/state.js";
import rawQuotes from "./quoteData.js";
import { buildEmptyStateDisplayModel, pickDailyQuote } from "./state.js";
import type { EmptyStateQuote } from "./types.js";

function renderEmptyState(quote: EmptyStateQuote): void {
  const model = buildEmptyStateDisplayModel(
    appState.getSnapshot(),
    sidebarState.getSessions(),
    quote,
  );

  const container = document.getElementById("empty-state");
  const titleEl = document.getElementById("empty-state-title");
  const bodyEl = document.getElementById("empty-state-body");
  if (!container || !titleEl || !bodyEl) {
    return;
  }

  container.hidden = !model.visible;
  if (titleEl.textContent !== model.quote.title) {
    titleEl.textContent = model.quote.title;
  }
  if (bodyEl.textContent !== model.quote.body) {
    bodyEl.textContent = model.quote.body;
  }
}

/** Update at local midnight and when a suspended or backgrounded window returns. */
export function initEmptyState(): void {
  const render = () => renderEmptyState(pickDailyQuote(rawQuotes));
  let midnightTimer: number | undefined;
  const refreshDailyQuote = () => {
    const now = new Date();
    renderEmptyState(pickDailyQuote(rawQuotes, now));
    window.clearTimeout(midnightTimer);
    const midnight = new Date(now.getFullYear(), now.getMonth(), now.getDate() + 1);
    midnightTimer = window.setTimeout(refreshDailyQuote, midnight.getTime() - now.getTime());
  };

  appState.subscribe(render);
  sidebarState.subscribe(render);
  window.addEventListener("focus", refreshDailyQuote);
  document.addEventListener("visibilitychange", () => {
    if (!document.hidden) refreshDailyQuote();
  });
  refreshDailyQuote();
}
