/**
 * Unit tests for the Main Content Empty State (`apps/ui/src/ts/main-content/empty-state/`):
 * - Validates `quote.json` schema, uniqueness, minimum length, and zero-emoji UI rule
 * - Verifies `quoteData.js` runtime module sync matches `quote.json`
 * - Verifies `pickDailyQuote` daily rollover and empty-array fallback
 * - Verifies `shouldShowEmptyState` & `buildEmptyStateDisplayModel` visibility rules
 */

import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { dirname, resolve } from "node:path";
import test from "node:test";
import { fileURLToPath } from "node:url";
import quoteData from "../src/ts/main-content/empty-state/quoteData.js";
import {
  buildEmptyStateDisplayModel,
  pickDailyQuote,
  shouldShowEmptyState,
} from "../src/ts/main-content/empty-state/state.js";
import type { EmptyStateQuote } from "../src/ts/main-content/empty-state/types.js";
import { appState } from "../src/ts/shared/state.js";
import type { SessionSummary } from "../src/ts/shared/types.js";

const __dirname = dirname(fileURLToPath(import.meta.url));
const QUOTE_JSON_PATH = resolve(
  __dirname,
  "..",
  "..",
  "src",
  "ts",
  "main-content",
  "empty-state",
  "quote.json",
);

const SAMPLE_SESSIONS: SessionSummary[] = [
  {
    id: "wrk_empty",
    mode: "work",
    connector_id: null,
    title: "New Conversation",
    host: "desktop",
    workspace_dir: "D:\\Operon",
    created_at: "2026-12-07T10:00:00Z",
    updated_at: "2026-12-07T10:00:00Z",
    message_count: 0,
    pinned: false,
    content_hash: "h_empty",
  },
  {
    id: "res_active",
    mode: "research",
    connector_id: null,
    title: "Grounded Research",
    host: "desktop",
    workspace_dir: null,
    created_at: "2026-12-07T10:00:00Z",
    updated_at: "2026-12-07T10:05:00Z",
    message_count: 4,
    pinned: false,
    content_hash: "h_res",
  },
];

test("quote.json contains well-formed, unique, substantial quotes and syncs into quoteData.js", () => {
  const raw = readFileSync(QUOTE_JSON_PATH, "utf8");
  const parsed = JSON.parse(raw) as EmptyStateQuote[];

  assert.ok(Array.isArray(parsed));
  assert.ok(parsed.length >= 12, `Expected at least 12 quotes, got ${parsed.length}`);
  assert.deepEqual(quoteData, parsed);

  const ids = new Set<string>();
  const emojiPattern = /\p{Extended_Pictographic}/u;

  for (const item of parsed) {
    assert.ok(item.id.trim().length > 0);
    assert.equal(ids.has(item.id), false, `Duplicate quote id: ${item.id}`);
    ids.add(item.id);

    assert.ok(item.title.trim().length >= 5, `Title too short for ${item.id}`);
    assert.ok(
      item.body.trim().length >= 150,
      `Body should be longer than short single-liners for ${item.id}`,
    );
    assert.equal(emojiPattern.test(item.title), false);
    assert.equal(emojiPattern.test(item.body), false);
  }
});

test("daily quotes stay fixed until local midnight and cycle without repeats", () => {
  const sample = quoteData.slice(0, 3);
  const morning = pickDailyQuote(sample, new Date(2026, 11, 31, 0, 0));
  const evening = pickDailyQuote(sample, new Date(2026, 11, 31, 23, 59, 59, 999));
  const tomorrow = pickDailyQuote(sample, new Date(2027, 0, 1, 0, 0));
  assert.equal(morning.id, evening.id);
  assert.notEqual(morning.id, tomorrow.id);
  assert.notEqual(tomorrow.id, pickDailyQuote(sample, new Date(2027, 0, 2)).id);
  assert.equal(morning.id, pickDailyQuote(sample, new Date(2027, 0, 3)).id);
  assert.notEqual(
    pickDailyQuote(sample, new Date(2027, 2, 14, 23)).id,
    pickDailyQuote(sample, new Date(2027, 2, 15, 0)).id,
  );
  assert.ok(pickDailyQuote([]).body.length > 0);
});

test("shouldShowEmptyState & buildEmptyStateDisplayModel hide quote once messages or streaming begin", () => {
  appState.resetForTests();
  const chosen = quoteData[0];

  // Idle (no session opened): visible across all modes and surfaces.
  for (const host of ["desktop", "mobile", "vscode", "chrome"] as const) {
    appState.initHostDefaults(host);
    const model = buildEmptyStateDisplayModel(appState.getSnapshot(), SAMPLE_SESSIONS, chosen);
    assert.equal(model.visible, true);
    assert.equal(model.quote.id, chosen.id);
  }

  // Empty new session (`message_count === 0`): still visible until 1st prompt starts.
  appState.initHostDefaults("desktop");
  appState.selectSession("wrk_empty", "D:\\Operon");
  assert.equal(shouldShowEmptyState(appState.getSnapshot(), SAMPLE_SESSIONS), true);

  // As soon as streaming starts on that session -> hides immediately.
  appState.setActiveStreamingSessionId("wrk_empty");
  assert.equal(shouldShowEmptyState(appState.getSnapshot(), SAMPLE_SESSIONS), false);
  appState.setActiveStreamingSessionId(null);

  // Active session with messages -> hidden.
  appState.selectSession("res_active", null);
  assert.equal(shouldShowEmptyState(appState.getSnapshot(), SAMPLE_SESSIONS), false);

  // Clearing session back to idle -> visible again.
  appState.selectSession(null, null);
  assert.equal(shouldShowEmptyState(appState.getSnapshot(), SAMPLE_SESSIONS), true);

  appState.resetForTests();
});
