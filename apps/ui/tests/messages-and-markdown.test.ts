/**
 * Comprehensive unit & integration tests for Main Content Messages, Node-based
 * Markdown compiler, WorkGroup/Diff helpers, Permission formatting, and Mock RPC
 * lifecycle (`apps/ui/tests/messages-and-markdown.test.ts`).
 */

import assert from "node:assert/strict";
import { existsSync } from "node:fs";
import { dirname, resolve } from "node:path";
import test from "node:test";
import { fileURLToPath } from "node:url";
import {
  computeAppendDiff,
  computeDiffBetweenTexts,
  computeWriteDiff,
  detectLanguageFromPath,
} from "../src/ts/main-content/messages/asistant/work-group/diff-utils.js";
import {
  buildToolHeaderPresentation,
  computeToolEditDiffStats,
  resolveDevToolFileIcon,
  shouldChainWheelToConversation,
} from "../src/ts/main-content/messages/asistant/work-group/tool-file-meta.js";
import { parseTodoBannerItems } from "../src/ts/main-content/messages/asistant/work-group/tool-card-renderers.js";
import {
  getToolFriendlyTitle,
  getWorkGroupSummaryText,
  renderWorkGroupElement,
  syncWorkGroupElement,
} from "../src/ts/main-content/messages/asistant/work-group/work-group.js";
import {
  compileMarkdownToHtml,
  sanitizeUrl,
} from "../src/ts/main-content/messages/markdown/parser.js";
import {
  forkSessionAtMessageIpc,
  loadSessionBundleIpc,
  respondToApprovalIpc,
  respondToAskIpc,
  rollbackSessionIpc,
  setMessageFeedbackIpc,
} from "../src/ts/main-content/messages/shared/ipc.js";
import {
  extractAssistantCopyText,
  mapSessionBundleToUiItems,
  MessagesStateManager,
} from "../src/ts/main-content/messages/shared/state.js";
import { formatApprovalDisplayInfo } from "../src/ts/main-content/permission/permission.js";
import { createMockTransport } from "../src/ts/shared/mockTransport.js";
import { resetRpcForTests, RpcClient } from "../src/ts/shared/rpc.js";
import type {
  SessionBundle,
  SessionEventNotification,
  SourceEntry,
} from "../src/ts/shared/types.js";

test("compileMarkdownToHtml renders GFM, fenced code, KaTeX math spans, and [[n]] citations safely", () => {
  const sources = new Map<number, SourceEntry>([
    [
      1,
      {
        index: 1,
        title: "Tauri IPC Docs",
        url: "https://v2.tauri.app/concept/inter-process-communication/",
        domain: "v2.tauri.app",
      },
    ],
  ]);

  const md = [
    "## Summary",
    "",
    "Round-trip latency scales as $O(N_{\\text{bytes}})$ and costs \\$100 [[1]].",
    "",
    "$$\\tau_{\\text{ipc}} = \\tau_{\\text{jni}} + \\frac{N}{B}$$",
    "",
    "```rust",
    'let price = "$100";',
    "fn ping() -> bool { true }",
    "```",
    "",
    "| Mode | Port |",
    "| :--- | :--- |",
    "| Mobile | None |",
    "",
    "<script>alert('xss')</script>",
    "[bad](javascript:alert(1))",
  ].join("\n");

  const html = compileMarkdownToHtml(md, sources);

  assert.ok(html.includes("<h2"));
  assert.ok(html.includes('class="math math-inline">O(N_{\\text{bytes}})</span>'));
  assert.ok(
    html.includes(
      'class="math math-display">\\tau_{\\text{ipc}} = \\tau_{\\text{jni}} + \\frac{N}{B}</div>',
    ),
  );
  assert.ok(html.includes('class="citation-pill" data-source-index="1"'));
  assert.ok(html.includes("Tauri IPC Docs (v2.tauri.app)"));
  assert.ok(html.includes('class="language-rust"'));
  assert.ok(html.includes("<table>"));
  // Raw script tags & javascript: links must be neutralized.
  assert.equal(html.includes("<script>"), false);
  assert.equal(html.includes("javascript:alert"), false);
  assert.equal(
    sanitizeUrl("https://github.com/lukagray-dev/Operon"),
    "https://github.com/lukagray-dev/Operon",
  );
  assert.equal(sanitizeUrl("javascript:alert(1)"), null);
});

test("mapSessionBundleToUiItems maps Research & Work transcripts and hides turn_timestamp", () => {
  const bundle: SessionBundle = {
    version: 1,
    id: "wrk_test_1",
    title: "Test Session",
    mode: "work",
    host: "desktop",
    connector_id: null,
    workspace_dir: "D:\\Operon",
    created_at: "2026-12-08T00:00:00Z",
    updated_at: "2026-12-08T00:01:00Z",
    messages: [
      {
        id: "m_ts",
        role: "system",
        kind: "turn_timestamp",
        timestamp: "2026-12-08T00:00:00Z",
        content: [{ type: "text", text: "> Date & Time" }],
      },
      {
        id: "m_u1",
        role: "user",
        kind: "message",
        timestamp: "2026-12-08T00:00:01Z",
        content: [
          { type: "text", text: "Check Cargo.toml" },
          {
            type: "media_ref",
            media_id: "med_1",
            mime_type: "image/png",
            filename: "arch.png",
            size_bytes: 2048,
          },
        ],
      },
      {
        id: "m_a1",
        role: "assistant",
        kind: "message",
        timestamp: "2026-12-08T00:00:02Z",
        content: [
          { type: "thinking", text: "Reading Cargo.toml first." },
          {
            type: "tool_use",
            id: "c1",
            name: "read_files",
            input: { paths: ["crates/operon-rs/Cargo.toml"] },
          },
          {
            type: "tool_use",
            id: "c2",
            name: "ask_question",
            input: { question: "Run clippy?", options: ["Yes", "No"] },
          },
        ],
      },
      {
        id: "m_t1",
        role: "tool",
        kind: "tool_result",
        timestamp: "2026-12-08T00:00:03Z",
        content: [
          {
            type: "tool_result",
            tool_use_id: "c1",
            name: "read_files",
            is_error: false,
            duration_ms: 25,
            content: '[package]\nname = "operon-rs"',
          },
          {
            type: "tool_result",
            tool_use_id: "c2",
            name: "ask_question",
            is_error: false,
            content: "=== User Answer ===\nQuestion: Run clippy?\nSelected: Yes",
          },
        ],
      },
      {
        id: "m_a2",
        role: "assistant",
        kind: "message",
        timestamp: "2026-12-08T00:00:05Z",
        feedback: "like",
        work_spans: [
          {
            id: "sp_1",
            started_at: "2026-12-08T00:00:01Z",
            ended_at: "2026-12-08T00:00:05Z",
            duration_ms: 4000,
            before_content_index: 0,
          },
        ],
        content: [{ type: "text", text: "Checked `Cargo.toml`." }],
      },
      {
        id: "m_cmp",
        role: "system",
        kind: "compaction",
        timestamp: "2026-12-08T00:01:00Z",
        compaction: { tokens_before: 100000, tokens_after: 12000, summary: "Summary text" },
        content: [{ type: "text", text: "Summary text" }],
      },
    ],
  };

  const items = mapSessionBundleToUiItems(bundle);
  assert.equal(items.length, 3);
  assert.equal(items[0].kind, "user");
  if (items[0].kind === "user") {
    assert.equal(items[0].attachments.length, 1);
    assert.equal(items[0].attachments[0].filename, "arch.png");
  }

  assert.equal(items[1].kind, "assistant");
  if (items[1].kind === "assistant") {
    assert.equal(items[1].actionMessageId, "m_a2");
    assert.equal(items[1].feedback, "like");
    assert.equal(items[1].blocks.length, 3);
    assert.equal(items[1].blocks[0].kind, "work_group");
    if (items[1].blocks[0].kind === "work_group") {
      assert.equal(items[1].blocks[0].data.elapsed_secs, 4);
      assert.equal(items[1].blocks[0].data.items.length, 2);
    }
    assert.equal(items[1].blocks[1].kind, "ask");
    if (items[1].blocks[1].kind === "ask") {
      assert.equal(items[1].blocks[1].data.is_answered, true);
      assert.equal(items[1].blocks[1].data.answer, "Yes");
    }
    assert.equal(extractAssistantCopyText(items[1]), "Checked `Cargo.toml`.");
  }

  assert.equal(items[2].kind, "compaction");
});

test("MessagesStateManager processes live streaming events deterministically", () => {
  const manager = new MessagesStateManager();
  const turnId = manager.startOptimisticTurn("wrk_stream", "Analyze build");
  assert.equal(manager.getStreamingTurnId(), turnId);

  manager.applySessionEvent("wrk_stream", {
    type: "WorkSpanTick",
    span_id: "s1",
    duration_ms: 1200,
  });
  manager.applySessionEvent("wrk_stream", { type: "ThinkingDelta", text: "Checking crate..." });
  manager.applySessionEvent("wrk_stream", {
    type: "ToolCallStart",
    call_id: "c1",
    name: "read_files",
  });
  manager.applySessionEvent("wrk_stream", {
    type: "ToolCallArgsReady",
    call_id: "c1",
    name: "read_files",
    args_json: JSON.stringify({ paths: ["Cargo.toml"] }),
  });
  manager.applySessionEvent("wrk_stream", {
    type: "ToolCallResult",
    call_id: "c1",
    name: "read_files",
    is_error: false,
    content: "[workspace]",
  });
  manager.applySessionEvent("wrk_stream", {
    type: "AskQuestion",
    request_id: "ask_1",
    question: "Proceed?",
    options: ["Yes", "No"],
  });
  manager.resolveAskQuestion("ask_1", "Yes");
  manager.applySessionEvent("wrk_stream", { type: "TextDelta", text: "Done." });
  manager.applySessionEvent("wrk_stream", {
    type: "WorkSpanClosed",
    span_id: "s1",
    duration_ms: 3200,
  });
  manager.applySessionEvent("wrk_stream", { type: "Done" });

  assert.equal(manager.getStreamingTurnId(), null);
  const turn = manager.getAssistantTurnById(turnId);
  assert.ok(turn);
  assert.equal(turn.blocks.length, 3);
  assert.equal(turn.blocks[0].kind, "work_group");
  if (turn.blocks[0].kind === "work_group") {
    assert.equal(turn.blocks[0].data.is_active, false);
    assert.equal(turn.blocks[0].data.elapsed_secs, 3);
  }
  assert.equal(turn.blocks[1].kind, "ask");
  if (turn.blocks[1].kind === "ask") {
    assert.equal(turn.blocks[1].data.is_answered, true);
    assert.equal(turn.blocks[1].data.answer, "Yes");
  }
  assert.equal(turn.blocks[2].kind, "text");
  manager.resetForTests();
});

test("Myers diff utilities, WorkGroup titles, and Permission labels behave accurately", () => {
  const diff = computeDiffBetweenTexts("a\nb\nc", "a\nx\nc\nd");
  assert.equal(diff.stats.insertions, 2);
  assert.equal(diff.stats.deletions, 1);

  const writeDiff = computeWriteDiff("line1\nline2");
  assert.equal(writeDiff.stats.insertions, 2);
  assert.equal(writeDiff.stats.deletions, 0);

  const appendDiff = computeAppendDiff("tail");
  assert.equal(appendDiff.stats.insertions, 1);

  assert.equal(detectLanguageFromPath("crates/operon-rs/Cargo.toml"), "toml");
  assert.equal(detectLanguageFromPath("apps/ui/src/ts/app.ts"), "typescript");
  assert.equal(
    getToolFriendlyTitle("read_files", JSON.stringify({ paths: ["a/b/main.rs#1-20"] })),
    "Reading main.rs",
  );
  assert.equal(
    getWorkGroupSummaryText([
      { kind: "thinking", thinking_text: "t", is_expanded: false },
      {
        kind: "tool",
        call_id: "1",
        tool_name: "read_files",
        tool_title: "Reading",
        tool_args: "{}",
        tool_result: "",
        tool_status: "completed",
        is_expanded: false,
      },
    ]),
    "Thought · 1 tool call",
  );
  assert.deepEqual(
    formatApprovalDisplayInfo("run_command", null, JSON.stringify({ command: "npm test" })),
    {
      displayAction: "execute",
      displayTarget: "npm test",
    },
  );
  assert.deepEqual(
    formatApprovalDisplayInfo(
      "browser_navigate",
      null,
      JSON.stringify({ action: "goto", url: "https://example.com" }),
    ),
    {
      displayAction: "control browser via",
      displayTarget: "https://example.com",
    },
  );
  assert.equal(
    getToolFriendlyTitle(
      "browser_fill",
      JSON.stringify({
        fields: [
          { ref: "e1", value: "Alex" },
          { ref: "e2", value: "a@b.com" },
        ],
      }),
    ),
    "Filling 2 form fields",
  );
  assert.equal(
    getToolFriendlyTitle("browser_click", JSON.stringify({ ref: "[e5]" })),
    "Clicking [e5]",
  );
});

test("resolveDevToolFileIcon and collapsed tool edit stats resolve real SVGs and diff totals", () => {
  const testDir = dirname(fileURLToPath(import.meta.url));
  const uiRoot = resolve(testDir, "..", "..");

  const samplePaths = [
    "crates/operon-rs/Cargo.toml",
    "crates/operon-rs/src/config/atomic.rs",
    "scripts/build-assets.mjs",
    "marked.esm.d.ts",
    "purify.es.d.mts",
    "apps/ui/src/index.html",
    "apps/ui/src/css/app.css",
    "Dockerfile",
    "worker.py",
  ];

  for (const p of samplePaths) {
    const iconUrl = resolveDevToolFileIcon(p);
    assert.ok(iconUrl && iconUrl.startsWith("./assets/icons/dev-tools/"), `Missing icon for ${p}`);
    const diskPath = resolve(uiRoot, "src", iconUrl.slice(2));
    assert.equal(existsSync(diskPath), true, `Expected SVG on disk at ${diskPath}`);
  }

  const editPres = buildToolHeaderPresentation(
    "edit_file",
    JSON.stringify({
      path: "crates/operon-rs/src/config/atomic.rs",
      old_string: "let a = 1;\nlet b = 2;",
      new_string: "let a = 1;\nlet b = 20;\nlet c = 30;",
    }),
    "completed",
  );
  assert.equal(editPres.isFileTool, true);
  assert.equal(editPres.verb, "Edited");
  assert.equal(editPres.fileName, "atomic.rs");
  assert.equal(editPres.fileIconSrc, "./assets/icons/dev-tools/language/rust.svg");
  assert.deepEqual(editPres.diffStats, { insertions: 2, deletions: 1 });

  const createPres = buildToolHeaderPresentation(
    "write_file",
    JSON.stringify({
      path: "src/marked.esm.d.ts",
      mode: "create",
      content: "line1\nline2\nline3\nline4\nline5\nline6",
    }),
    "completed",
  );
  assert.equal(createPres.verb, "Created");
  assert.equal(createPres.fileIconSrc, "./assets/icons/dev-tools/language/typescript.svg");
  assert.deepEqual(createPres.diffStats, { insertions: 6, deletions: 0 });

  const readPres = buildToolHeaderPresentation(
    "read_files",
    JSON.stringify({ paths: ["crates/operon-rs/Cargo.toml#1-14"] }),
    "completed",
  );
  assert.equal(readPres.verb, "Read");
  assert.equal(readPres.fileName, "Cargo.toml");
  assert.equal(readPres.fileIconSrc, "./assets/icons/dev-tools/language/toml.svg");
  assert.equal(readPres.extraSuffix, null);
  assert.equal(readPres.diffStats, null);

  // Multi-file reads must never display `(+N)` or diff counts beside the filename.
  const multiReadPres = buildToolHeaderPresentation(
    "read_files",
    JSON.stringify({
      paths: ["src/DeviceIdManager.kt", "src/MainActivity.kt", "src/SimCardManager.kt"],
    }),
    "completed",
  );
  assert.equal(multiReadPres.fileName, "DeviceIdManager.kt");
  assert.equal(multiReadPres.extraSuffix, null);
  assert.equal(multiReadPres.diffStats, null);
  assert.equal(
    getToolFriendlyTitle("read_files", JSON.stringify({ paths: ["a.kt", "b.kt"] })),
    "Reading a.kt",
  );

  assert.equal(computeToolEditDiffStats("run_command", JSON.stringify({ command: "ls" })), null);

  // Wheel scroll chaining: chains to conversation when card has no vertical overflow or hits top/bottom.
  assert.equal(
    shouldChainWheelToConversation({
      scrollTop: 0,
      scrollHeight: 180,
      clientHeight: 280,
      deltaY: 40,
      deltaX: 0,
    }),
    true,
  );
  assert.equal(
    shouldChainWheelToConversation({
      scrollTop: 0,
      scrollHeight: 281,
      clientHeight: 280,
      deltaY: 40,
      deltaX: 0,
    }),
    true,
  );
  assert.equal(
    shouldChainWheelToConversation({
      scrollTop: 40,
      scrollHeight: 500,
      clientHeight: 280,
      deltaY: 40,
      deltaX: 0,
    }),
    false,
  );
  assert.equal(
    shouldChainWheelToConversation({
      scrollTop: 0,
      scrollHeight: 500,
      clientHeight: 280,
      deltaY: -40,
      deltaX: 0,
    }),
    true,
  );
  assert.equal(
    shouldChainWheelToConversation({
      scrollTop: 220,
      scrollHeight: 500,
      clientHeight: 280,
      deltaY: 40,
      deltaX: 0,
    }),
    true,
  );
  assert.equal(
    shouldChainWheelToConversation({
      scrollTop: 0,
      scrollHeight: 500,
      clientHeight: 280,
      deltaY: 10,
      deltaX: 40,
    }),
    false,
  );
});

test("Messages IPC integrates end-to-end with mockTransport for feedback, fork, rollback, ask & approval", async () => {
  const client = new RpcClient(createMockTransport("desktop"));
  resetRpcForTests(client);

  const events: SessionEventNotification[] = [];
  const off = client.onNotification<SessionEventNotification>("session.event", (evt) =>
    events.push(evt),
  );

  try {
    // 1. Load Research & Work mock bundles cleanly.
    const research = await loadSessionBundleIpc("res_01J9X8K2M4N6P8Q0R2S4T6V8W0");
    assert.ok((research.sources?.length ?? 0) >= 1);
    assert.ok(research.messages.length >= 2);

    const work = await loadSessionBundleIpc("wrk_01J9X9A1B2C3D4E5F6G7H8J9K0");
    assert.ok(work.messages.length >= 2);
    const firstUserId = work.messages[0].id;
    const firstAsstId = work.messages[1].id;

    // 2. Toggle assistant feedback (`dislike` -> `null`).
    const fb1 = await setMessageFeedbackIpc(work.id, firstAsstId, "dislike");
    assert.equal(fb1.feedback, "dislike");
    const fb2 = await setMessageFeedbackIpc(work.id, firstAsstId, null);
    assert.equal(fb2.feedback, null);

    // 3. Fork from specific assistant turn.
    const forked = await forkSessionAtMessageIpc(work.id, firstAsstId);
    assert.ok(forked.title.endsWith("(Fork)"));
    const forkedBundle = await loadSessionBundleIpc(forked.id);
    assert.equal(forkedBundle.forked_from?.message_id, firstAsstId);

    // 4. Rollback prior to a user message strips trailing turns cleanly.
    const rolled = await rollbackSessionIpc(work.id, firstUserId, false);
    assert.equal(
      rolled.messages.some((m) => m.id === firstUserId),
      false,
    );

    // 5. Interactive AskQuestion pause/resume flow.
    await client.call("session.send", { session_id: work.id, text: "Trigger ask flow" });
    await new Promise((r) => setTimeout(r, 70));
    const askEvt = events.find((e) => e.session_id === work.id && e.event.type === "AskQuestion");
    assert.ok(askEvt && askEvt.event.type === "AskQuestion");
    await respondToAskIpc(work.id, askEvt.event.request_id, "Run UI unit tests only");
    await new Promise((r) => setTimeout(r, 80));

    // 6. Interactive OutOfBoundsDirPrompt pause/resume flow.
    await client.call("session.send", { session_id: work.id, text: "Trigger oob directory check" });
    await new Promise((r) => setTimeout(r, 70));
    const oobEvt = events.find(
      (e) => e.session_id === work.id && e.event.type === "OutOfBoundsDirPrompt",
    );
    assert.ok(oobEvt && oobEvt.event.type === "OutOfBoundsDirPrompt");
    await respondToApprovalIpc(work.id, oobEvt.event.request_id, "allow_and_add");
    await new Promise((r) => setTimeout(r, 80));

    assert.ok(
      events.filter((e) => e.session_id === work.id && e.event.type === "Done").length >= 2,
    );
  } finally {
    off();
    resetRpcForTests(null);
  }
});

test("the first prompt in a newly selected session replaces stale transcript rows immediately", () => {
  const messages = new MessagesStateManager();
  messages.startOptimisticTurn("previous-session", "Previous prompt");

  const snapshots: string[][] = [];
  messages.subscribe(() => {
    snapshots.push(
      messages.getItems().flatMap((item) => (item.kind === "user" ? [item.text] : [])),
    );
  });
  const turnId = messages.startOptimisticTurn("fresh-session", "First prompt after restart");

  // The only change published for the new session contains the prompt and a live assistant turn.
  assert.deepEqual(snapshots, [["First prompt after restart"]]);
  assert.equal(messages.getSessionId(), "fresh-session");
  assert.equal(messages.getStreamingTurnId(), turnId);
  assert.equal(messages.getItems().length, 2);
  messages.clear();
});

test("WorkGroup renders thinking deltas as formatted Markdown during streaming and finalization", async () => {
  interface StubEl {
    tagName: string;
    className: string;
    textContent: string;
    innerHTML: string;
    children: StubEl[];
    attrs: Map<string, string>;
    dataset: Record<string, string>;
    isConnected: boolean;
    classList: {
      add: (...cls: string[]) => void;
      remove: (...cls: string[]) => void;
      toggle: (cls: string, force?: boolean) => boolean;
      contains: (cls: string) => boolean;
    };
    setAttribute: (k: string, v: string) => void;
    getAttribute: (k: string) => string | null;
    addEventListener: () => void;
    appendChild: (child: StubEl) => StubEl;
    append: (...nodes: StubEl[]) => void;
    insertBefore: (node: StubEl, ref: StubEl | null) => StubEl;
    replaceWith: (node: StubEl) => void;
    remove: () => void;
    querySelector: (selector: string) => StubEl | null;
    querySelectorAll: (selector: string) => StubEl[];
  }

  const makeEl = (tag: string): StubEl => {
    const classes = new Set<string>();
    const el: StubEl = {
      tagName: tag.toUpperCase(),
      get className() {
        return Array.from(classes).join(" ");
      },
      set className(value: string) {
        classes.clear();
        for (const part of value.split(/\s+/).filter(Boolean)) classes.add(part);
      },
      textContent: "",
      innerHTML: "",
      children: [],
      attrs: new Map<string, string>(),
      dataset: {},
      isConnected: true,
      classList: {
        add: (...cls) => cls.forEach((c) => classes.add(c)),
        remove: (...cls) => cls.forEach((c) => classes.delete(c)),
        toggle: (cls, force) => {
          const next = force ?? !classes.has(cls);
          if (next) classes.add(cls);
          else classes.delete(cls);
          return next;
        },
        contains: (cls) => classes.has(cls),
      },
      setAttribute: (k, v) => {
        el.attrs.set(k, v);
        if (k.startsWith("data-")) {
          const camel = k.slice(5).replace(/-([a-z])/g, (_, ch: string) => ch.toUpperCase());
          el.dataset[camel] = v;
        }
      },
      getAttribute: (k) => el.attrs.get(k) ?? null,
      addEventListener: () => {},
      appendChild: (child) => {
        el.children.push(child);
        return child;
      },
      append: (...nodes) => {
        el.children.push(...nodes);
      },
      insertBefore: (node, ref) => {
        const idx = ref ? el.children.indexOf(ref) : -1;
        if (idx >= 0) el.children.splice(idx, 0, node);
        else el.children.push(node);
        return node;
      },
      replaceWith: () => {},
      remove: () => {},
      querySelector: (selector) => el.querySelectorAll(selector)[0] ?? null,
      querySelectorAll: (selector) => {
        const cls = selector.startsWith(".") ? selector.slice(1) : null;
        const matches: StubEl[] = [];
        const walk = (node: StubEl) => {
          for (const child of node.children) {
            if (cls && child.classList.contains(cls)) matches.push(child);
            walk(child);
          }
        };
        walk(el);
        return matches;
      },
    };
    return el;
  };

  const g = globalThis as unknown as { document?: unknown };
  const prevDoc = g.document;
  g.document = {
    createElement: (tag: string) => makeEl(tag),
  };

  try {
    const initial = renderWorkGroupElement(
      {
        is_active: true,
        is_expanded: true,
        elapsed_secs: 1,
        items: [
          {
            kind: "thinking",
            thinking_text: "Checking **config** and `state.ts`",
            is_expanded: false,
          },
        ],
      },
      () => {},
      () => {},
    );

    const thinkingEl = (initial.element as unknown as StubEl).querySelector(
      ".work-group-thinking-text",
    );
    assert.ok(thinkingEl);
    assert.equal(thinkingEl.classList.contains("markdown-body"), true);
    assert.ok(thinkingEl.innerHTML.includes("<strong>config</strong>"));
    assert.ok(thinkingEl.innerHTML.includes("<code>state.ts</code>"));

    // Streaming delta updates HTML on the next flush.
    syncWorkGroupElement(
      initial.element,
      {
        is_active: true,
        is_expanded: true,
        elapsed_secs: 2,
        items: [
          {
            kind: "thinking",
            thinking_text: "Checking **config** and `state.ts`\n\n- step one\n- step two",
            is_expanded: false,
          },
        ],
      },
      () => {},
      () => {},
    );
    await new Promise((r) => setTimeout(r, 30));
    assert.ok(thinkingEl.innerHTML.includes("<ul>"));
    assert.ok(thinkingEl.innerHTML.includes("<li>step one</li>"));

    // Settling finalizes immediately (including math span markup) without stale text.
    syncWorkGroupElement(
      initial.element,
      {
        is_active: false,
        is_expanded: true,
        elapsed_secs: 3,
        items: [
          {
            kind: "thinking",
            thinking_text: "Cost is $O(n)$ with **done**.",
            is_expanded: false,
          },
        ],
      },
      () => {},
      () => {},
    );
    assert.ok(thinkingEl.innerHTML.includes('class="math math-inline">O(n)</span>'));
    assert.ok(thinkingEl.innerHTML.includes("<strong>done</strong>"));
  } finally {
    if (prevDoc === undefined) delete g.document;
    else g.document = prevDoc;
  }
});

test("parseTodoBannerItems and MessagesStateManager keep todos live via TodosUpdated", () => {
  const parsed = parseTodoBannerItems(
    [
      "=== Session Todos (3 items) ===",
      "[x] todo_01: Inspect files (completed)",
      "[~] todo_02: Wire backend (in_progress)",
      "[ ] todo_03: Run tests (pending)",
    ].join("\n"),
  );
  assert.deepEqual(parsed, [
    { id: "todo_01", content: "Inspect files", status: "completed" },
    { id: "todo_02", content: "Wire backend", status: "in_progress" },
    { id: "todo_03", content: "Run tests", status: "pending" },
  ]);

  const messages = new MessagesStateManager();
  messages.startOptimisticTurn("wrk_todos", "Plan the change");
  messages.applySessionEvent("wrk_todos", {
    type: "ToolCallStart",
    call_id: "call_todo_1",
    name: "todo_create",
  });
  const turn = messages.getItems().find((it) => it.kind === "assistant");
  assert.ok(turn && turn.kind === "assistant");
  const wg = turn.blocks.find((b) => b.kind === "work_group");
  assert.ok(wg && wg.kind === "work_group");
  const tool = wg.data.items.find((it) => it.kind === "tool");
  assert.ok(tool && tool.kind === "tool");
  assert.equal(tool.is_expanded, true);

  messages.applySessionEvent("wrk_todos", {
    type: "TodosUpdated",
    todos: parsed,
  });
  assert.deepEqual(messages.getTodos(), parsed);
  messages.clear();
  assert.deepEqual(messages.getTodos(), []);
});
