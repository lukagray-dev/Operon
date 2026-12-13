/**
 * Pure state, quote selection, and visibility logic for the Empty State
 * (`apps/ui/src/ts/main-content/empty-state/state.ts`).
 *
 * Kept 100% DOM-free so random quote selection and session-visibility rules
 * are deterministically unit-tested in Node.
 */

import { isMobileRemoteDisconnected } from "../../remote/state.js";
import type { AppStateSnapshot } from "../../shared/state.js";
import type { SessionSummary } from "../../shared/types.js";
import type { EmptyStateDisplayModel, EmptyStateQuote } from "./types.js";

const FALLBACK_QUOTE: EmptyStateQuote = {
  id: "fallback-keep-building",
  title: "Silence After Midnight",
  body: "Nobody is coming to rescue the potential you keep postponing. Pick up the hard problem in front of you and build until your output leaves no room for doubt.",
};

/**
 * Selects a quote uniformly at random from `quotes`.
 * Uses `crypto.getRandomValues` when available so every app launch surfaces a fresh quote.
 */
export function pickRandomQuote(
  quotes: readonly EmptyStateQuote[],
  randomFraction?: () => number,
): EmptyStateQuote {
  if (quotes.length === 0) {
    return { ...FALLBACK_QUOTE };
  }

  let fraction: number;
  if (randomFraction) {
    fraction = randomFraction();
  } else if (
    typeof globalThis.crypto !== "undefined" &&
    typeof globalThis.crypto.getRandomValues === "function"
  ) {
    const buf = new Uint32Array(1);
    globalThis.crypto.getRandomValues(buf);
    fraction = buf[0] / 0x1_0000_0000;
  } else {
    fraction = Math.random();
  }

  const clamped = Math.max(0, Math.min(0.999999999, fraction));
  const index = Math.floor(clamped * quotes.length);
  return quotes[index];
}

/**
 * Determines whether the empty-state quote should be visible.
 *
 * Visible whenever no session is opened (`activeSessionId === null`), or when
 * an opened session still has zero messages and is not actively streaming.
 */
export function shouldShowEmptyState(
  snapshot: AppStateSnapshot,
  sessions: readonly SessionSummary[],
): boolean {
  if (isMobileRemoteDisconnected(snapshot)) {
    return false;
  }

  if (snapshot.activeSessionId === null) {
    return true;
  }

  if (snapshot.activeStreamingSessionId === snapshot.activeSessionId) {
    return false;
  }

  const activeSession = sessions.find(
    (item) => item.id === snapshot.activeSessionId && !item.archived,
  );
  if (!activeSession) {
    return true;
  }

  return activeSession.message_count === 0;
}

/** Computes the complete DOM-free presentation model for `#empty-state`. */
export function buildEmptyStateDisplayModel(
  snapshot: AppStateSnapshot,
  sessions: readonly SessionSummary[],
  selectedQuote: EmptyStateQuote,
): EmptyStateDisplayModel {
  return {
    visible: shouldShowEmptyState(snapshot, sessions),
    quote: selectedQuote,
  };
}
