/**
 * Comprehensive unit & integration tests for the cross-surface Main Content Input Panel:
 * - Project & Git Branch wrapper visibility before vs. after 1st user message (`work` vs `research`)
 * - Consistent bottom-docked input rules across `desktop`, `mobile`, `vscode`, and `chrome`
 * - 6.5-line textarea auto-grow cap and scroll handoff (`computeTextareaAutoHeight`)
 * - Context window SVG ring math, threshold warnings (`80%`/`95%`), and tooltip formatting
 * - Viewport-clamped popover placement (`computeInputPopoverCoordinates`)
 * - Provider icon resolution, file size formatting, and `appState` auto-approve / model sync
 * - Full JSON-RPC 2.0 `input/ipc.ts` + `mockTransport.ts` flow (`provider.list`,
 *   `workspace.branches`/`checkout`, `session.send` streaming, and `session.cancel`)
 */

import assert from "node:assert/strict";
import test from "node:test";
import {
  cancelSessionTurnIpc,
  checkoutWorkspaceBranchIpc,
  createSessionIpc,
  getSessionContextIpc,
  listProvidersIpc,
  listWorkspaceBranchesIpc,
  sendSessionMessageIpc,
} from "../src/ts/main-content/input/ipc.js";
import {
  applySelectedModelContextLimit,
  buildInputDisplayModel,
  computeContextUsageMetrics,
  computeInputPopoverCoordinates,
  computeTextareaAutoHeight,
  detectInputTrigger,
  hasTerminalMention,
  parseCompactSlashCommand,
  parseMcpSlashPrompt,
  formatFileSize,
  formatReasoningLabel,
  getMentionCategoriesForMode,
  getSlashCommandsForMode,
  isConnectorSession,
  resolveProviderIconClass,
  shouldShowProjectBranchBar,
} from "../src/ts/main-content/input/state.js";
import type { InputLocalState } from "../src/ts/main-content/input/types.js";
import {
  computeVoiceFrequencyBars,
  WebViewVoiceController,
} from "../src/ts/main-content/input/voice.js";
import { createMockTransport } from "../src/ts/shared/mockTransport.js";
import { resetRpcForTests, RpcClient } from "../src/ts/shared/rpc.js";
import { appState } from "../src/ts/shared/state.js";
import type {
  SessionEventNotification,
  SessionSummary,
  StorageChangedNotification,
} from "../src/ts/shared/types.js";

function makeLocalState(overrides: Partial<InputLocalState> = {}): InputLocalState {
  return {
    draftText: "",
    attachments: [],
    draftHasUserMessage: false,
    isVoiceListening: false,
    usedInputTokens: 0,
    contextWindowLimit: 0,
    compactionThresholdRatio: 0.95,
    availableBranches: ["main", "feat/input-panel"],
    providers: [],
    ...overrides,
  };
}

const SAMPLE_SESSIONS: SessionSummary[] = [
  {
    id: "wrk_empty_proj",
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
    id: "wrk_active_proj",
    mode: "work",
    connector_id: null,
    title: "Build Shared Input Panel",
    host: "desktop",
    workspace_dir: "D:\\Operon",
    created_at: "2026-12-07T10:00:00Z",
    updated_at: "2026-12-07T10:05:00Z",
    message_count: 2,
    pinned: false,
    content_hash: "h_active",
  },
  {
    id: "wrk_standalone",
    mode: "work",
    connector_id: null,
    title: "Standalone Work Chat",
    host: "desktop",
    workspace_dir: null,
    created_at: "2026-12-07T10:00:00Z",
    updated_at: "2026-12-07T10:00:00Z",
    message_count: 0,
    pinned: false,
    content_hash: "h_stand",
  },
  {
    id: "chn_telegram",
    mode: "work",
    connector_id: "mcp_telegram",
    title: "Mobile Check-in",
    host: null,
    workspace_dir: "D:\\Operon",
    created_at: "2026-12-07T10:00:00Z",
    updated_at: "2026-12-07T10:00:00Z",
    message_count: 0,
    pinned: false,
    content_hash: "h_chn",
  },
  {
    id: "res_empty",
    mode: "research",
    connector_id: null,
    title: "New Research",
    host: "desktop",
    workspace_dir: null,
    created_at: "2026-12-07T10:00:00Z",
    updated_at: "2026-12-07T10:00:00Z",
    message_count: 0,
    pinned: false,
    content_hash: "h_res",
  },
];

test("shouldShowProjectBranchBar & buildInputDisplayModel enforce pre-first-message Work workspace rules", () => {
  appState.resetForTests();
  appState.initHostDefaults("desktop");
  appState.setActiveMode("work");
  appState.setActiveWorkspaceDir("D:\\Operon");
  appState.setActiveBranchName("feat/input-panel");

  // 1. Draft new Work session with active workspace -> shows Project + Branch.
  // Before any model is configured/selected, fallback label & unavailable context show cleanly.
  const unconfiguredDraftModel = buildInputDisplayModel(
    appState.getSnapshot(),
    SAMPLE_SESSIONS,
    makeLocalState({ draftText: "Audit input CSS" }),
  );
  assert.equal(unconfiguredDraftModel.showProjectBranchBar, true);
  assert.equal(unconfiguredDraftModel.projectName, "Operon");
  assert.equal(unconfiguredDraftModel.hasGitRepo, true);
  assert.equal(unconfiguredDraftModel.branchName, "feat/input-panel");

  // Non-Git workspace folder shows "No repo" instead of fabricating "main".
  appState.setActiveBranchName(null);
  const nonRepoModel = buildInputDisplayModel(
    appState.getSnapshot(),
    SAMPLE_SESSIONS,
    makeLocalState({ availableBranches: [], draftText: "Inspect folder" }),
  );
  assert.equal(nonRepoModel.hasGitRepo, false);
  assert.equal(nonRepoModel.branchName, "No repo");
  appState.setActiveBranchName("feat/input-panel");
  assert.equal(unconfiguredDraftModel.hasSelectedModel, false);
  assert.equal(unconfiguredDraftModel.modelLabel, "Select model");
  assert.equal(unconfiguredDraftModel.providerIconClass, "");
  assert.equal(unconfiguredDraftModel.showReasoningLabel, false);
  assert.equal(unconfiguredDraftModel.contextMetrics.isConfigured, false);
  assert.equal(unconfiguredDraftModel.contextMetrics.limitTokens, 0);
  assert.equal(
    unconfiguredDraftModel.contextMetrics.tooltipText,
    "Context window: Unavailable (no model selected)",
  );
  assert.equal(unconfiguredDraftModel.canSubmit, false);

  // Once a concrete model is selected, submit becomes enabled and real limit shows.
  appState.setSelectedModel("work", {
    provider: "anthropic",
    model: "claude-sonnet-5-5",
    modelLabel: "Sonnet 5.5",
    reasoning: "high",
    contextWindowLimit: 200000,
  });
  const draftModel = buildInputDisplayModel(
    appState.getSnapshot(),
    SAMPLE_SESSIONS,
    makeLocalState({ draftText: "Audit input CSS" }),
  );
  assert.equal(draftModel.hasSelectedModel, true);
  assert.equal(draftModel.modelLabel, "Sonnet 5.5");
  assert.equal(draftModel.contextMetrics.isConfigured, true);
  assert.equal(draftModel.contextMetrics.limitTokens, 200000);
  assert.equal(draftModel.canSubmit, true);

  // 2. Empty saved project Work session (0 messages) -> still shows Project + Branch.
  appState.selectSession("wrk_empty_proj", "D:\\Operon");
  const emptySessionModel = buildInputDisplayModel(
    appState.getSnapshot(),
    SAMPLE_SESSIONS,
    makeLocalState(),
  );
  assert.equal(emptySessionModel.showProjectBranchBar, true);

  // 3. Immediately after sending the 1st user message -> hides Project + Branch.
  const afterFirstSendModel = buildInputDisplayModel(
    appState.getSnapshot(),
    SAMPLE_SESSIONS,
    makeLocalState({ draftHasUserMessage: true }),
  );
  assert.equal(afterFirstSendModel.showProjectBranchBar, false);

  // 4. Existing conversation with messages -> never shows Project + Branch.
  appState.selectSession("wrk_active_proj", "D:\\Operon");
  const activeModel = buildInputDisplayModel(
    appState.getSnapshot(),
    SAMPLE_SESSIONS,
    makeLocalState(),
  );
  assert.equal(activeModel.showProjectBranchBar, false);

  // 5. Standalone Work session (`workspace_dir: null`) & Connector session -> never show bar.
  appState.selectSession("wrk_standalone", null);
  assert.equal(
    shouldShowProjectBranchBar(appState.getSnapshot(), SAMPLE_SESSIONS[2], false),
    false,
  );
  appState.selectSession("chn_telegram", "D:\\Operon");
  assert.equal(
    shouldShowProjectBranchBar(appState.getSnapshot(), SAMPLE_SESSIONS[3], false),
    false,
  );

  appState.resetForTests();
});

test("Research mode never shows Project + Branch across any frontend surface", () => {
  for (const host of ["desktop", "mobile", "vscode", "chrome"] as const) {
    appState.resetForTests();
    appState.initHostDefaults(host);
    appState.setActiveWorkspaceDir("D:\\Operon");
    appState.setActiveMode("research");

    const model = buildInputDisplayModel(appState.getSnapshot(), SAMPLE_SESSIONS, makeLocalState());
    assert.equal(model.showProjectBranchBar, false);
    assert.equal(model.resolvedWorkspaceDir, null);
    assert.equal(model.placeholderText, "Ask anything to research...");
  }

  // VS Code and Chrome in Work mode with a project workspace show the bar before 1st message.
  for (const host of ["vscode", "chrome"] as const) {
    appState.resetForTests();
    appState.initHostDefaults(host);
    appState.setActiveWorkspaceDir("D:\\Operon");
    const model = buildInputDisplayModel(appState.getSnapshot(), SAMPLE_SESSIONS, makeLocalState());
    assert.equal(model.showProjectBranchBar, true);
    assert.equal(model.projectName, "Operon");
  }

  appState.resetForTests();
});

test("computeTextareaAutoHeight grows up to 6.5 lines before enabling scroll", () => {
  const single = computeTextareaAutoHeight(22, 22, 6.5, 22);
  assert.equal(single.heightPx, 22);
  assert.equal(single.shouldScroll, false);

  const fourLines = computeTextareaAutoHeight(88, 22, 6.5, 22);
  assert.equal(fourLines.heightPx, 88);
  assert.equal(fourLines.shouldScroll, false);

  const sixHalfLines = computeTextareaAutoHeight(143, 22, 6.5, 22);
  assert.equal(sixHalfLines.heightPx, 143);
  assert.equal(sixHalfLines.shouldScroll, false);

  const tenLines = computeTextareaAutoHeight(220, 22, 6.5, 22);
  assert.equal(tenLines.heightPx, 143);
  assert.equal(tenLines.shouldScroll, true);
});

test("computeContextUsageMetrics calculates ring fill, warnings, unconfigured fallback, and detailed tooltip", () => {
  const unconfigured = computeContextUsageMetrics(0, 0, 0.95);
  assert.equal(unconfigured.isConfigured, false);
  assert.equal(unconfigured.limitTokens, 0);
  assert.equal(unconfigured.percent, 0);
  assert.equal(unconfigured.isWarning, false);
  assert.equal(unconfigured.isCritical, false);
  assert.equal(unconfigured.strokeDashoffset, Number(unconfigured.strokeDasharray));
  assert.equal(unconfigured.tooltipText, "Context window: Unavailable (no model selected)");

  const usedWithoutLimit = computeContextUsageMetrics(1250, 0, 0.95);
  assert.equal(usedWithoutLimit.isConfigured, false);
  assert.equal(usedWithoutLimit.limitTokens, 0);
  assert.equal(
    usedWithoutLimit.tooltipText,
    "Context window: 1,250 tokens used (limit unavailable)",
  );

  const empty = computeContextUsageMetrics(0, 200000, 0.95);
  assert.equal(empty.isConfigured, true);
  assert.equal(empty.percent, 0);
  assert.equal(empty.isWarning, false);
  assert.equal(empty.isCritical, false);
  assert.equal(empty.strokeDashoffset, Number(empty.strokeDasharray));
  assert.ok(empty.tooltipText.includes("0 / 200,000 tokens (0%)"));
  assert.ok(empty.tooltipText.includes("Auto-compacts at 95%"));

  const half = computeContextUsageMetrics(100000, 200000, 0.95);
  assert.equal(half.percent, 50);
  assert.ok(Math.abs(half.strokeDashoffset - Number(half.strokeDasharray) / 2) < 0.01);

  const warn = computeContextUsageMetrics(170000, 200000, 0.95);
  assert.equal(warn.isWarning, true);
  assert.equal(warn.isCritical, false);

  const critical = computeContextUsageMetrics(192000, 200000, 0.95);
  assert.equal(critical.isWarning, false);
  assert.equal(critical.isCritical, true);

  const clamped = computeContextUsageMetrics(250000, 200000, 0.95);
  assert.equal(clamped.percent, 100);
  assert.equal(clamped.strokeDashoffset, 0);
});

test("computeInputPopoverCoordinates clamps cleanly across wide Desktop and narrow Chrome/Mobile viewports", () => {
  // Docked footer model selector on wide Desktop opens cleanly above anchor.
  const desktopModel = computeInputPopoverCoordinates(
    { left: 900, right: 1080, top: 740, bottom: 766 },
    { width: 268, height: 240 },
    { width: 1280, height: 800 },
    "end",
    true,
  );
  assert.equal(desktopModel.placement, "top");
  assert.equal(desktopModel.left, 812);
  assert.equal(desktopModel.top, 492);

  // Narrow 320px Chrome side panel keeps popover inside [8, 320 - 268 - 8].
  const narrowChrome = computeInputPopoverCoordinates(
    { left: 40, right: 310, top: 520, bottom: 546 },
    { width: 268, height: 220 },
    { width: 320, height: 600 },
    "end",
    true,
  );
  assert.ok(narrowChrome.left >= 8);
  assert.ok(narrowChrome.left + 268 <= 312);
  assert.equal(narrowChrome.placement, "top");

  // Top-anchored popover near top edge flips below cleanly.
  const flippedBelow = computeInputPopoverCoordinates(
    { left: 20, right: 120, top: 24, bottom: 50 },
    { width: 220, height: 180 },
    { width: 400, height: 600 },
    "start",
    true,
  );
  assert.equal(flippedBelow.placement, "bottom");
  assert.equal(flippedBelow.top, 58);
});

test("provider icon mapping, formatting helpers, and appState toggles behave deterministically", () => {
  assert.equal(resolveProviderIconClass("gemini"), "icon-provider-google");
  assert.equal(resolveProviderIconClass("Anthropic"), "icon-provider-anthropic");
  assert.equal(resolveProviderIconClass("openai"), "icon-provider-openai");
  assert.equal(resolveProviderIconClass("unknown-x"), "icon-provider-custom");

  assert.equal(formatReasoningLabel("high"), "High");
  assert.equal(formatReasoningLabel("off"), "Off");
  assert.equal(formatFileSize(512), "512 B");
  assert.equal(formatFileSize(2048), "2.0 KB");
  assert.equal(formatFileSize(3 * 1024 * 1024), "3.0 MB");

  appState.resetForTests();
  assert.equal(appState.getAutoApprove(), false);
  assert.equal(appState.toggleAutoApprove(), true);
  assert.equal(appState.getAutoApprove(), true);

  appState.setSelectedModel("work", {
    provider: "anthropic",
    model: "claude-sonnet-5-5",
    modelLabel: "Sonnet 5.5",
    reasoning: "low",
    contextWindowLimit: 200000,
  });
  assert.equal(appState.getSelectedModel("work").modelLabel, "Sonnet 5.5");
  assert.equal(appState.getSelectedModel("work").reasoning, "low");

  appState.setActiveMode("work");
  const lowReasoningModel = buildInputDisplayModel(
    appState.getSnapshot(),
    SAMPLE_SESSIONS,
    makeLocalState(),
  );
  assert.equal(lowReasoningModel.showReasoningLabel, true);
  assert.equal(lowReasoningModel.reasoningLabel, "Low");

  // When reasoning effort is "off", hide the label beside the model name.
  appState.setSelectedModel("work", {
    provider: "anthropic",
    model: "claude-sonnet-5-5",
    modelLabel: "Sonnet 5.5",
    reasoning: "off",
    contextWindowLimit: 200000,
  });
  const offReasoningModel = buildInputDisplayModel(
    appState.getSnapshot(),
    SAMPLE_SESSIONS,
    makeLocalState(),
  );
  assert.equal(offReasoningModel.showReasoningLabel, false);
  assert.equal(offReasoningModel.reasoningLabel, "");
  assert.equal(offReasoningModel.showAutoApproveButton, true);

  // Research mode hides the Auto-approve button on every host surface.
  for (const host of ["desktop", "mobile", "vscode", "chrome"] as const) {
    appState.initHostDefaults(host);
    appState.setActiveMode("research");
    const researchModel = buildInputDisplayModel(
      appState.getSnapshot(),
      SAMPLE_SESSIONS,
      makeLocalState(),
    );
    assert.equal(researchModel.showAutoApproveButton, false, `Expected hidden on ${host}`);
  }
  appState.resetForTests();
});

test("Input IPC wrappers integrate with mockTransport for providers, branches, send streaming, and cancel", async () => {
  const client = new RpcClient(createMockTransport("desktop"));
  resetRpcForTests(client);

  const sessionEvents: SessionEventNotification[] = [];
  const storageEvents: StorageChangedNotification[] = [];
  const unsubSession = client.onNotification<SessionEventNotification>("session.event", (evt) =>
    sessionEvents.push(evt),
  );
  const unsubStorage = client.onNotification<StorageChangedNotification>("storage.changed", (evt) =>
    storageEvents.push(evt),
  );

  try {
    // 1. Provider catalog
    const catalog = await listProvidersIpc();
    assert.ok(catalog.providers.length >= 3);
    assert.equal(catalog.defaults.work_provider, "gemini");

    // 2. Git branch listing & checkout (including non-repo folder)
    const nonRepo = await listWorkspaceBranchesIpc("D:\\PlainFolder");
    assert.equal(nonRepo.is_git_repo, false);
    assert.equal(nonRepo.current_branch, null);
    assert.deepEqual(nonRepo.branches, []);

    const branches = await listWorkspaceBranchesIpc("D:\\Operon");
    assert.equal(branches.is_git_repo, true);
    assert.equal(branches.current_branch, "main");
    assert.ok(branches.branches.includes("feat/input-panel"));
    const checkedOut = await checkoutWorkspaceBranchIpc("D:\\Operon", "feat/input-panel");
    assert.equal(checkedOut.current_branch, "feat/input-panel");

    // 3. Create fresh Work project session (0 messages before 1st prompt)
    const created = await createSessionIpc("work", "D:\\Operon");
    assert.equal(created.message_count, 0);
    const initialBundle = await getSessionContextIpc(created.id);
    assert.equal(initialBundle.messages.length, 0);
    assert.equal(initialBundle.context?.last_input_tokens, 0);

    // 4. Send 1st user message and await simulated streaming completion
    const sendRes = await sendSessionMessageIpc({
      session_id: created.id,
      text: "Verify input panel streaming flow",
      provider: "gemini",
      model: "gemini-4-hydrogen",
      reasoning_effort: "high",
      auto_approve: true,
    });
    assert.equal(sendRes.accepted, true);

    await new Promise((resolve) => setTimeout(resolve, 230));

    const updatedBundle = await getSessionContextIpc(created.id);
    assert.ok(updatedBundle.messages.length >= 2);
    assert.ok((updatedBundle.context?.last_input_tokens ?? 0) > 0);
    assert.ok(
      sessionEvents.some((e) => e.session_id === created.id && e.event.type === "TextDelta"),
    );
    assert.ok(sessionEvents.some((e) => e.session_id === created.id && e.event.type === "Done"));
    assert.ok(storageEvents.some((s) => s.scopes.includes("session")));

    // 5. Mid-stream cancel emits Cancelled + Done cleanly
    await sendSessionMessageIpc({
      session_id: created.id,
      text: "Cancel me mid-stream",
    });
    await cancelSessionTurnIpc(created.id);
    await new Promise((resolve) => setTimeout(resolve, 20));
    assert.ok(
      sessionEvents.some((e) => e.session_id === created.id && e.event.type === "Cancelled"),
    );
  } finally {
    unsubSession();
    unsubStorage();
    resetRpcForTests(null);
  }
});

test("switching active model mid-session immediately updates context window limit even when usedInputTokens > 0", () => {
  appState.resetForTests();
  appState.initHostDefaults("desktop");
  appState.setActiveMode("work");
  appState.selectSession("wrk_active_proj", "D:\\Operon");
  appState.setSelectedModel("work", {
    provider: "nvidia",
    model: "nvidia/nemotron-3.5-lightning-30b-a3b",
    modelLabel: "Nemotron 3.5",
    reasoning: "medium",
    contextWindowLimit: 128000,
  });

  const local = makeLocalState({
    usedInputTokens: 64000,
    contextWindowLimit: 128000,
  });

  const before = buildInputDisplayModel(appState.getSnapshot(), SAMPLE_SESSIONS, local);
  assert.equal(before.contextMetrics.limitTokens, 128000);
  assert.equal(before.contextMetrics.percent, 50);

  // Simulate selecting a larger-context model while the session already has 64k tokens.
  appState.setSelectedModel("work", {
    provider: "anthropic",
    model: "claude-sonnet-4-5",
    modelLabel: "Claude Sonnet 4.5",
    reasoning: "medium",
    contextWindowLimit: 200000,
  });
  applySelectedModelContextLimit(local, 200000);

  const after = buildInputDisplayModel(appState.getSnapshot(), SAMPLE_SESSIONS, local);
  assert.equal(after.contextMetrics.limitTokens, 200000);
  assert.equal(after.contextMetrics.percent, 32);
  assert.ok(after.contextMetrics.tooltipText.includes("64,000 / 200,000 tokens (32%)"));

  appState.resetForTests();
});

test("MCP slash commands extract the selected server without editing the prompt body", () => {
  assert.deepEqual(parseMcpSlashPrompt(" /mcp:my%20calendar Check today\nand tomorrow"), {
    serverId: "my calendar",
    text: "Check today\nand tomorrow",
  });
  assert.equal(parseMcpSlashPrompt("explain /mcp:calendar"), null);
  assert.equal(parseMcpSlashPrompt("/mcp:invalid%"), null);
  assert.equal(parseMcpSlashPrompt("/plan Add calendar support"), null);
});

test("detectInputTrigger triggers at start or after whitespace and filters slash/mention options by mode", () => {
  assert.deepEqual(detectInputTrigger("/", 1), {
    trigger: "/",
    query: "",
    startIndex: 0,
    endIndex: 1,
  });
  assert.deepEqual(detectInputTrigger("hello /pl", 9), {
    trigger: "/",
    query: "pl",
    startIndex: 6,
    endIndex: 9,
  });
  assert.equal(detectInputTrigger("http://example.com", 18), null);
  assert.equal(detectInputTrigger("email@domain", 12), null);
  assert.deepEqual(detectInputTrigger("check @src", 10), {
    trigger: "@",
    query: "src",
    startIndex: 6,
    endIndex: 10,
  });

  const workCommands = getSlashCommandsForMode("work").map((c) => c.label);
  assert.deepEqual(workCommands, ["Side Question", "Compact", "Grill", "Plan", "Cron"]);

  const researchCommands = getSlashCommandsForMode("research").map((c) => c.label);
  assert.deepEqual(researchCommands, ["Side Question", "Compact", "Grill", "Cron"]);

  assert.equal(parseCompactSlashCommand("/compact"), "");
  assert.equal(parseCompactSlashCommand("  /compact  keep API schema  "), "keep API schema");
  assert.equal(parseCompactSlashCommand("/compact\npreserve test names"), "preserve test names");
  assert.equal(parseCompactSlashCommand("/compaction foo"), null);
  assert.equal(parseCompactSlashCommand("run /compact now"), null);

  const workMentions = getMentionCategoriesForMode("work", "desktop", true).map((c) => c.label);
  assert.deepEqual(workMentions, ["Files", "Directories", "Rules", "Terminal"]);

  const vscodeMentions = getMentionCategoriesForMode("work", "vscode", true).map((c) => c.label);
  assert.deepEqual(vscodeMentions, ["Files", "Directories", "Rules", "Terminal"]);

  const mobileMentions = getMentionCategoriesForMode("work", "mobile", true).map((c) => c.label);
  assert.deepEqual(mobileMentions, ["Files", "Directories", "Rules"]);

  const chromeMentions = getMentionCategoriesForMode("work", "chrome", true).map((c) => c.label);
  assert.deepEqual(chromeMentions, ["Files", "Directories", "Rules"]);

  const researchMentions = getMentionCategoriesForMode("research", "desktop", false).map(
    (c) => c.label,
  );
  assert.deepEqual(researchMentions, ["Rules", "Terminal"]);

  assert.equal(hasTerminalMention("@terminal"), true);
  assert.equal(hasTerminalMention("check @terminal."), true);
  assert.equal(hasTerminalMention("why did @terminal fail?"), true);
  assert.equal(hasTerminalMention("@terminal2"), false);
  assert.equal(hasTerminalMention("email@terminal"), false);
});

test("computeVoiceFrequencyBars normalizes frequency bins into 4 bounded levels", () => {
  assert.deepEqual(computeVoiceFrequencyBars(new Uint8Array(0)), [0.2, 0.2, 0.2, 0.2]);
  const silent = computeVoiceFrequencyBars(new Uint8Array(16).fill(0));
  assert.deepEqual(silent, [0.18, 0.18, 0.18, 0.18]);
  const loud = computeVoiceFrequencyBars(new Uint8Array(16).fill(255));
  assert.deepEqual(loud, [1, 1, 1, 1]);
});

test("WebViewVoiceController uses native voice.start/voice.event/voice.stop on desktop", async () => {
  let notificationHandler: ((raw: string) => void) | null = null;
  const calledMethods: string[] = [];

  const client = new RpcClient({
    label: "Test Voice Transport",
    async sendRaw(payload: string): Promise<string> {
      const req = JSON.parse(payload) as { id: number; method: string };
      calledMethods.push(req.method);
      if (req.method === "voice.start") {
        return JSON.stringify({
          jsonrpc: "2.0",
          id: req.id,
          result: { supported: true, engine: "windows_system_speech" },
        });
      }
      if (req.method === "voice.stop") {
        return JSON.stringify({
          jsonrpc: "2.0",
          id: req.id,
          result: { stopped: true },
        });
      }
      throw new Error(`Unexpected RPC method: ${req.method}`);
    },
    onNotification(handler) {
      notificationHandler = handler;
      return () => {
        notificationHandler = null;
      };
    },
  });

  resetRpcForTests(client);
  try {
    const controller = new WebViewVoiceController();
    const transcripts: string[] = [];
    const listeningStates: boolean[] = [];
    const errors: string[] = [];

    await controller.start(
      {
        getBaseText: () => "Hello",
        onTranscript: (t) => transcripts.push(t),
        onListeningChange: (l) => listeningStates.push(l),
        onFrequencyFrame: () => {},
        onError: (err) => errors.push(err),
      },
      "desktop",
    );

    assert.deepEqual(calledMethods, ["voice.start"]);
    assert.equal(controller.isActive(), true);
    assert.deepEqual(errors, []);

    const emit = notificationHandler as ((raw: string) => void) | null;
    assert.ok(emit, "expected voice.event subscription");
    emit(
      JSON.stringify({
        jsonrpc: "2.0",
        method: "voice.event",
        params: { kind: "interim", text: "world" },
      }),
    );
    emit(
      JSON.stringify({
        jsonrpc: "2.0",
        method: "voice.event",
        params: { kind: "final", text: "world today" },
      }),
    );

    assert.deepEqual(transcripts, ["Hello world", "Hello world today"]);

    controller.stop({
      onListeningChange: (l) => listeningStates.push(l),
      onFrequencyFrame: () => {},
    });
    assert.equal(controller.isActive(), false);
    assert.deepEqual(listeningStates, [true, false]);
    assert.deepEqual(calledMethods, ["voice.start", "voice.stop"]);
  } finally {
    resetRpcForTests(null);
  }
});

test("WebViewVoiceController falls back to native voice when Chrome Web Speech hits network error", async () => {
  const calledMethods: string[] = [];
  const client = new RpcClient({
    label: "Test Chrome Fallback Transport",
    async sendRaw(payload: string): Promise<string> {
      const req = JSON.parse(payload) as { id: number; method: string };
      calledMethods.push(req.method);
      if (req.method === "voice.start") {
        return JSON.stringify({
          jsonrpc: "2.0",
          id: req.id,
          result: { supported: true, engine: "windows_system_speech" },
        });
      }
      return JSON.stringify({
        jsonrpc: "2.0",
        id: req.id,
        result: { stopped: true },
      });
    },
    onNotification() {
      return () => {};
    },
  });

  class FakeSpeechRecognition extends EventTarget {
    continuous = false;
    interimResults = false;
    lang = "";
    onresult: ((event: Event) => void) | null = null;
    onerror: ((event: Event & { error: string }) => void) | null = null;
    onend: (() => void) | null = null;
    start() {
      const errEvt = new Event("error") as Event & { error: string };
      errEvt.error = "network";
      this.onerror?.(errEvt);
    }
    stop() {}
    abort() {}
  }

  const g = globalThis as unknown as {
    window?: Record<string, unknown>;
  };
  const prevWindow = g.window;
  g.window = {
    webkitSpeechRecognition: FakeSpeechRecognition,
    cancelAnimationFrame: () => {},
  };
  resetRpcForTests(client);

  try {
    const controller = new WebViewVoiceController();
    const errors: string[] = [];
    await controller.start(
      {
        getBaseText: () => "",
        onTranscript: () => {},
        onListeningChange: () => {},
        onFrequencyFrame: () => {},
        onError: (err) => errors.push(err),
      },
      "chrome",
    );

    await new Promise((r) => setTimeout(r, 15));
    assert.deepEqual(errors, []);
    assert.deepEqual(calledMethods, ["voice.start"]);
    assert.equal(controller.isActive(), true);
    controller.stop();
  } finally {
    resetRpcForTests(null);
    if (prevWindow === undefined) {
      delete g.window;
    } else {
      g.window = prevWindow;
    }
  }
});

test("WebViewVoiceController on vscode succeeds with native voice even when WebView getUserMedia is denied", async () => {
  const calledMethods: string[] = [];
  const frames: Array<[number, number, number, number]> = [];
  const errors: string[] = [];

  const client = new RpcClient({
    label: "Test VS Code Voice Transport",
    async sendRaw(payload: string): Promise<string> {
      const req = JSON.parse(payload) as { id: number; method: string };
      calledMethods.push(req.method);
      if (req.method === "voice.start") {
        return JSON.stringify({
          jsonrpc: "2.0",
          id: req.id,
          result: { supported: true, engine: "windows_system_speech" },
        });
      }
      return JSON.stringify({
        jsonrpc: "2.0",
        id: req.id,
        result: { stopped: true },
      });
    },
    onNotification() {
      return () => {};
    },
  });

  const g = globalThis as unknown as {
    navigator?: unknown;
  };
  const prevNavDesc = Object.getOwnPropertyDescriptor(globalThis, "navigator");
  Object.defineProperty(globalThis, "navigator", {
    configurable: true,
    value: {
      language: "en-US",
      mediaDevices: {
        async getUserMedia() {
          throw new DOMException("Permission denied by WebView iframe", "NotAllowedError");
        },
      },
    },
  });
  resetRpcForTests(client);

  try {
    const controller = new WebViewVoiceController();
    await controller.start(
      {
        getBaseText: () => "",
        onTranscript: () => {},
        onListeningChange: () => {},
        onFrequencyFrame: (bars) => frames.push(bars),
        onError: (err) => errors.push(err),
      },
      "vscode",
    );

    assert.deepEqual(errors, []);
    assert.deepEqual(calledMethods, ["voice.start"]);
    assert.equal(controller.isActive(), true);
    assert.ok(frames.length >= 1);
    controller.stop();
  } finally {
    resetRpcForTests(null);
    if (prevNavDesc) {
      Object.defineProperty(globalThis, "navigator", prevNavDesc);
    } else {
      delete g.navigator;
    }
  }
});

test("isConnectorSession allows direct startup prompts when activeSession is null and VS Code auto-allows project folder", async () => {
  assert.equal(isConnectorSession(null), false);
  assert.equal(isConnectorSession(SAMPLE_SESSIONS[0]), false);
  assert.equal(isConnectorSession(SAMPLE_SESSIONS[3]), true);

  // Opening VS Code with a workspace folder immediately exposes the Project/Branch draft bar
  // so users can send prompts directly without clicking New Conversation first.
  appState.resetForTests();
  appState.initHostDefaults("vscode", "workspace", null, "D:\\Operon");
  appState.setSelectedModel("work", {
    provider: "gemini",
    model: "gemini-4-hydrogen",
    modelLabel: "Gemini 4 Hydrogen",
    reasoning: "high",
    contextWindowLimit: 200000,
  });
  const vsLaunchModel = buildInputDisplayModel(
    appState.getSnapshot(),
    SAMPLE_SESSIONS,
    makeLocalState({ draftText: "Explain this repository" }),
  );
  assert.equal(vsLaunchModel.activeSession, null);
  assert.equal(vsLaunchModel.showProjectBranchBar, true);
  assert.equal(vsLaunchModel.projectName, "Operon");
  assert.equal(vsLaunchModel.canSubmit, true);

  // Desktop/Chrome/Mobile launch with activeSessionId === null and canSubmit === true once model is ready.
  for (const host of ["desktop", "chrome", "mobile"] as const) {
    appState.resetForTests();
    appState.initHostDefaults(host);
    const mode = appState.getActiveMode();
    appState.setSelectedModel(mode, {
      provider: "gemini",
      model: "gemini-4-hydrogen",
      modelLabel: "Gemini 4 Hydrogen",
      reasoning: "medium",
      contextWindowLimit: 200000,
    });
    const launchModel = buildInputDisplayModel(
      appState.getSnapshot(),
      SAMPLE_SESSIONS,
      makeLocalState({ draftText: "Hello Operon" }),
    );
    assert.equal(launchModel.activeSession, null);
    assert.equal(launchModel.showProjectBranchBar, false);
    assert.equal(launchModel.canSubmit, true);
  }

  // Verify `workspace.allow_directory` and `session.create` with host="vscode" auto-populate allowed_directories.
  const client = new RpcClient(createMockTransport("vscode"));
  resetRpcForTests(client);
  appState.resetForTests();
  appState.initHostDefaults("vscode", "workspace", null, "D:\\VsAutoAllow");
  try {
    const allowRes = await client.call<{ ok: boolean; allowed_directories: string[] }>(
      "workspace.allow_directory",
      { workspace_dir: "D:\\VsOnOpen" },
    );
    assert.equal(allowRes.ok, true);
    assert.ok(allowRes.allowed_directories.includes("D:\\VsOnOpen"));

    const created = await createSessionIpc("work", "D:\\VsAutoAllow");
    assert.equal(created.workspace_dir, "D:\\VsAutoAllow");
    const settings = await client.call<{ permissions: { allowed_directories: string[] } }>(
      "settings.get",
    );
    assert.ok(settings.permissions.allowed_directories.includes("D:\\VsAutoAllow"));
  } finally {
    appState.resetForTests();
    resetRpcForTests(null);
  }
});
