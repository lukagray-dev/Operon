/**
 * Cross-Surface Main Content Empty State Controller
 * (`apps/ui/src/ts/main-content/empty-state/emptyState.ts`).
 *
 * Selects a random quote from `quote.json` (compiled via `quoteData.js` for strict
 * CSP compatibility across Tauri, VS Code, and Chrome) once on app launch and renders
 * it vertically centered inside `#main-messages-area` using `--assistant-font`.
 */

import { sidebarState } from "../../left-sidebar/state.js";
import { appState } from "../../shared/state.js";
import type { HostKind } from "../../shared/types.js";
import rawQuotes from "./quoteData.js";
import { buildEmptyStateDisplayModel, pickRandomQuote } from "./state.js";
import type { EmptyStateQuote } from "./types.js";

let sessionQuote: EmptyStateQuote | null = null;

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

/** Initializes the Empty State quote view and subscribes to session state changes. */
export function initEmptyState(_host: HostKind): EmptyStateQuote {
  sessionQuote = pickRandomQuote(rawQuotes);
  renderEmptyState(sessionQuote);

  appState.subscribe(() => {
    if (sessionQuote) {
      renderEmptyState(sessionQuote);
    }
  });

  sidebarState.subscribe(() => {
    if (sessionQuote) {
      renderEmptyState(sessionQuote);
    }
  });

  return sessionQuote;
}
