/**
 * Unit tests for the Main Content Empty State (`apps/ui/src/ts/main-content/empty-state/`):
 * - Validates `quote.json` schema, uniqueness, minimum length, and zero-emoji UI rule
 * - Verifies `quoteData.js` runtime module sync matches `quote.json`
 * - Verifies `pickRandomQuote` uniformity and empty-array fallback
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
  pickRandomQuote,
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
    channel: null,
    role: "owner",
    title: "New Conversation",
    host: "desktop",
    workspace_dir: "D:\\Operon",
    created_at: "2026-12-07T10:00:00Z",
    updated_at: "2026-12-07T10:00:00Z",
    message_count: 0,
    pinned: false,
    archived: false,
    content_hash: "h_empty",
  },
  {
    id: "res_active",
    mode: "research",
    channel: null,
    role: "owner",
    title: "Grounded Research",
    host: "desktop",
    workspace_dir: null,
    created_at: "2026-12-07T10:00:00Z",
    updated_at: "2026-12-07T10:05:00Z",
    message_count: 4,
    pinned: false,
    archived: false,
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

test("pickRandomQuote selects across indices deterministically and handles empty input", () => {
  const sample: EmptyStateQuote[] = [
    { id: "q1", title: "First", body: "First body text" },
    { id: "q2", title: "Second", body: "Second body text" },
    { id: "q3", title: "Third", body: "Third body text" },
  ];

  assert.equal(pickRandomQuote(sample, () => 0).id, "q1");
  assert.equal(pickRandomQuote(sample, () => 0.45).id, "q2");
  assert.equal(pickRandomQuote(sample, () => 0.999).id, "q3");
  assert.equal(pickRandomQuote(sample, () => 1.5).id, "q3");

  const fallback = pickRandomQuote([]);
  assert.ok(fallback.title.length > 0);
  assert.ok(fallback.body.length > 0);

  const livePick = pickRandomQuote(quoteData);
  assert.ok(quoteData.some((q) => q.id === livePick.id));
});

test("shouldShowEmptyState & buildEmptyStateDisplayModel hide quote once messages or streaming begin", () => {
  appState.resetForTests();
  const chosen = quoteData[0];

  // Idle (no session opened): visible across all modes and surfaces.
  for (const host of ["desktop", "mobile", "vscode", "chrome"] as const) {
    appState.initHostDefaults(host);
    const model = buildEmptyStateDisplayModel(
      appState.getSnapshot(),
      SAMPLE_SESSIONS,
      chosen,
    );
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
