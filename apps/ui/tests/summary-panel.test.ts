/** Verify the overview layout and mode-specific session navigation. */
import assert from "node:assert/strict";
import test from "node:test";
import {
  mapSessionBundleToUiItems,
  MessagesStateManager,
} from "../src/ts/main-content/messages/shared/state.js";
import type { UiConversationItem } from "../src/ts/main-content/messages/shared/types.js";
import {
  buildSummaryPanelDisplayModel,
  extractSummaryItemsFromMessages,
  formatMediaSizeLabel,
  isSummaryPanelEligible,
  resolveSummaryPanelLayoutMode,
  SUMMARY_DOCK_MIN_STAGE_WIDTH_PX,
} from "../src/ts/main-content/summary-panel/state.js";
import { buildRightSidebarDisplayModel } from "../src/ts/right-sidebar/state.js";
import { resolveMobileBackAction } from "../src/ts/shared/mobileNav.js";
import { createMockTransport } from "../src/ts/shared/mockTransport.js";
import { resetRpcForTests, RpcClient } from "../src/ts/shared/rpc.js";
import { appState } from "../src/ts/shared/state.js";
import type { SessionBundle, SessionSummary } from "../src/ts/shared/types.js";

const SAMPLE_SESSIONS: SessionSummary[] = [
  {
    id: "res_01",
    mode: "research",
    connector_id: null,
    title: "Research Topic",
    host: "desktop",
    workspace_dir: null,
    created_at: "2026-12-01T10:00:00Z",
    updated_at: "2026-12-01T10:05:00Z",
    message_count: 2,
    pinned: false,
    content_hash: "h1",
  },
  {
    id: "wrk_01",
    mode: "work",
    connector_id: null,
    title: "Implement Summary Panel",
    host: "desktop",
    workspace_dir: "D:\\Operon",
    created_at: "2026-12-02T10:00:00Z",
    updated_at: "2026-12-02T10:20:00Z",
    message_count: 4,
    pinned: true,
    content_hash: "h2",
  },
];

test("Summary opens in both modes and requires a connected cockpit on mobile", () => {
  for (const host of ["desktop", "mobile", "vscode", "chrome"] as const) {
    appState.resetForTests();
    appState.initHostDefaults(host);
    assert.equal(isSummaryPanelEligible(appState.getSnapshot(), SAMPLE_SESSIONS), false);
    for (const session of SAMPLE_SESSIONS) {
      if (host === "mobile" && session.mode === "work") {
        appState.setRemoteStatus({ connected: true, deviceId: "dev_desk_1" });
      }
      appState.setActiveMode(session.mode);
      appState.selectSession(session.id, session.workspace_dir);
      if (host === "mobile") {
        appState.setRemoteStatus({ connected: false, deviceId: null });
        assert.equal(isSummaryPanelEligible(appState.getSnapshot(), SAMPLE_SESSIONS), false);
        appState.setRemoteStatus({ connected: true, deviceId: "dev_desk_1" });
        appState.setActiveMode(session.mode);
        appState.selectSession(session.id, session.workspace_dir);
      }
      assert.equal(isSummaryPanelEligible(appState.getSnapshot(), SAMPLE_SESSIONS), true);
      appState.setOverviewOpen(true);
      if (host === "mobile") {
        appState.setRemoteStatus({ connected: false, deviceId: null });
        assert.equal(appState.getOverviewOpen(), false);
      }
    }
    appState.selectSession(null, null);
    assert.equal(appState.getOverviewOpen(), false);
  }
  appState.resetForTests();
});

test("Work and Research summary actions match the sidebar on every host", () => {
  for (const host of ["desktop", "vscode", "chrome", "mobile"] as const) {
    for (const session of SAMPLE_SESSIONS) {
      appState.resetForTests();
      appState.initHostDefaults(host);
      appState.setActiveMode(session.mode);
      appState.selectSession(session.id, session.workspace_dir);
      const snapshot = appState.getSnapshot();
      const summary = buildSummaryPanelDisplayModel(snapshot, SAMPLE_SESSIONS, [], 960);
      const sidebar = buildRightSidebarDisplayModel(snapshot, [], 960);
      assert.deepEqual(
        summary.navActions.map((action) => action.label),
        sidebar.quickActions.map((action) => action.label),
      );
      if (host === "desktop" && session.mode === "research") {
        assert.deepEqual(
          summary.navActions.map((action) => action.label),
          ["Browser", "Side Chat"],
        );
      }
    }
  }
  appState.resetForTests();
});

test("Work Sub Agents publish live status and the child trace on both outcomes", () => {
  appState.resetForTests();
  appState.initHostDefaults("desktop");
  appState.setActiveMode("work");
  const sessionId = "wrk_subagents";
  appState.selectSession(sessionId, null);
  const manager = new MessagesStateManager();
  const statuses: string[][] = [];
  manager.subscribe(() => {
    const view = buildRightSidebarDisplayModel(appState.getSnapshot(), manager.getItems(), 960);
    statuses.push(
      view.subAgents.map((agent) => `${agent.subagent_session_id}:${agent.tool_status}`),
    );
  });
  manager.startOptimisticTurn(sessionId, "Check the patch");
  for (const callId of ["success", "failure"]) {
    manager.applySessionEvent(sessionId, {
      type: "ToolCallStart",
      call_id: callId,
      name: "subagent",
    });
    manager.applySessionEvent(sessionId, {
      type: "SubagentSpawned",
      call_id: callId,
      subagent_session_id: `sub_${callId}`,
      title: "Check patch",
    });
    if (callId === "success") {
      manager.applySessionEvent(sessionId, {
        type: "SubagentCompleted",
        call_id: callId,
        subagent_session_id: "sub_success",
        summary: "Checked the patch",
      });
    } else {
      manager.applySessionEvent(sessionId, {
        type: "SubagentFailed",
        call_id: callId,
        subagent_session_id: "sub_failure",
        error: "Workspace unavailable",
      });
    }
  }

  assert.deepEqual(statuses.slice(1), [
    ["sub_success:running"],
    ["sub_success:completed"],
    ["sub_success:completed", "sub_failure:running"],
    ["sub_success:completed", "sub_failure:failed"],
  ]);
  manager.finishStreamingTurn();
  appState.resetForTests();
});

test("resolveSummaryPanelLayoutMode switches Desktop docked vs floating and Mobile bottom-sheet", () => {
  assert.equal(
    resolveSummaryPanelLayoutMode({
      eligible: false,
      overviewOpen: true,
      hostKind: "desktop",
      stageWidthPx: 1200,
    }),
    "hidden",
  );

  assert.equal(
    resolveSummaryPanelLayoutMode({
      eligible: true,
      overviewOpen: false,
      hostKind: "desktop",
      stageWidthPx: 1200,
    }),
    "hidden",
  );

  // Wide desktop docks on right and pushes conversation left.
  assert.equal(
    resolveSummaryPanelLayoutMode({
      eligible: true,
      overviewOpen: true,
      hostKind: "desktop",
      stageWidthPx: SUMMARY_DOCK_MIN_STAGE_WIDTH_PX,
    }),
    "docked",
  );

  // Explicit float override works when wide enough to dock.
  assert.equal(
    resolveSummaryPanelLayoutMode({
      eligible: true,
      overviewOpen: true,
      hostKind: "desktop",
      stageWidthPx: 1100,
      modeOverride: "floating",
    }),
    "floating",
  );

  // Narrow desktop (< threshold) always falls back to floating overlay.
  assert.equal(
    resolveSummaryPanelLayoutMode({
      eligible: true,
      overviewOpen: true,
      hostKind: "desktop",
      stageWidthPx: SUMMARY_DOCK_MIN_STAGE_WIDTH_PX - 1,
      modeOverride: "docked",
    }),
    "floating",
  );

  // Mobile connected remote cockpit always uses bottom-sheet.
  assert.equal(
    resolveSummaryPanelLayoutMode({
      eligible: true,
      overviewOpen: true,
      hostKind: "mobile",
      stageWidthPx: 390,
    }),
    "bottom-sheet",
  );
});

test("extractSummaryItemsFromMessages extracts Artifacts, Media, Review files, and Terminal commands", async () => {
  const client = new RpcClient(createMockTransport("desktop"));
  resetRpcForTests(client);

  try {
    const res = await client.call<{ session: SessionBundle }>("session.get", {
      session_id: "wrk_01J9X9A1B2C3D4E5F6G7H8J9K0",
    });
    const uiItems = mapSessionBundleToUiItems(res.session);
    const extracted = extractSummaryItemsFromMessages(uiItems);

    // Media section contains the uploaded PNG attachment.
    assert.equal(extracted.media.length, 1);
    assert.equal(extracted.media[0].filename, "architecture-wireframe.png");
    assert.equal(formatMediaSizeLabel(extracted.media[0].sizeBytes), "47 KB");

    // Artifacts section contains both PLAN.md and SUMMARY.md (Walkthrough).
    assert.equal(extracted.artifacts.length, 2);
    assert.equal(extracted.artifacts[0].kind, "plan");
    assert.equal(extracted.artifacts[1].kind, "walkthrough");

    // Review modified files & Terminal commands are tracked for inline previews.
    assert.ok(extracted.modifiedFiles.some((f) => f.fileName === "atomic.rs"));
    assert.ok(extracted.commands.some((c) => c.command.includes("cargo test")));

    // Build full display model and verify the desktop Work action order.
    appState.resetForTests();
    appState.initHostDefaults("desktop");
    appState.setActiveMode("work");
    appState.selectSession(res.session.id, res.session.workspace_dir);
    appState.setOverviewOpen(true);

    const model = buildSummaryPanelDisplayModel(
      appState.getSnapshot(),
      [
        {
          id: res.session.id,
          mode: res.session.mode,
          connector_id: res.session.connector_id,
          title: res.session.title,
          host: res.session.host,
          workspace_dir: res.session.workspace_dir,
          created_at: res.session.created_at,
          updated_at: res.session.updated_at,
          message_count: res.session.messages.length,
          pinned: true,
          content_hash: "h",
        },
      ],
      uiItems,
      960,
    );

    assert.equal(model.layoutMode, "docked");
    assert.equal(model.canDock, true);
    assert.deepEqual(
      model.navActions.map((a) => a.label),
      ["Open File", "Review", "Terminal", "Browser", "Side Question"],
    );
  } finally {
    resetRpcForTests(null);
    appState.resetForTests();
  }
});

test("openSummaryTarget updates rightSidebarTab/flags and Mobile back dismisses overview sheet", () => {
  appState.resetForTests();
  appState.initHostDefaults("mobile");
  appState.setActiveMode("work");
  appState.setRemoteStatus({ connected: true, deviceId: "dev_desk_1" });
  appState.selectSession("wrk_01", "D:\\Operon");
  appState.setOverviewOpen(true);

  appState.openSummaryTarget("terminal");
  assert.equal(appState.getRightSidebarOpen(), true);
  assert.equal(appState.getRightSidebarTab(), "terminal");
  assert.equal(appState.getTerminalOpen(), true);

  appState.setRightSidebarOpen(false);
  const backAction = resolveMobileBackAction({
    hasDialog: false,
    hasPopover: false,
    snapshot: appState.getSnapshot(),
  });
  assert.equal(backAction, "overview");

  appState.resetForTests();
});

test("extractSummaryItemsFromMessages tracks Background Tasks lifecycle", () => {
  const runningItems: UiConversationItem[] = [
    {
      kind: "assistant",
      id: "asst_bg_1",
      actionMessageId: "asst_bg_1",
      timestamp: "2026-12-20T10:00:00Z",
      model: "gpt-4o",
      feedback: null,
      citedSourceIndices: [],
      blocks: [
        {
          kind: "work_group",
          data: {
            span_id: "wg_1",
            elapsed_secs: 1,
            is_expanded: false,
            is_active: false,
            items: [
              {
                kind: "tool",
                call_id: "c1",
                tool_name: "run_command",
                tool_title: "Running: npm run dev",
                tool_args: JSON.stringify({ command: "npm run dev", is_daemon: true }),
                tool_result: "=== Command still running in background (task_id: task_abc12345) ===",
                tool_status: "completed",
                duration_ms: 1000,
                is_expanded: false,
              },
            ],
          },
        },
      ],
    },
  ];
  const runningExtracted = extractSummaryItemsFromMessages(runningItems);
  assert.deepEqual(runningExtracted.backgroundTasks, [
    { taskId: "task_abc12345", command: "npm run dev", status: "running" },
  ]);

  const killedItems: UiConversationItem[] = [
    ...runningItems,
    {
      kind: "assistant",
      id: "asst_bg_2",
      actionMessageId: "asst_bg_2",
      timestamp: "2026-12-20T10:01:00Z",
      model: "gpt-4o",
      feedback: null,
      citedSourceIndices: [],
      blocks: [
        {
          kind: "work_group",
          data: {
            span_id: "wg_2",
            elapsed_secs: 1,
            is_expanded: false,
            is_active: false,
            items: [
              {
                kind: "tool",
                call_id: "c2",
                tool_name: "manage_task",
                tool_title: "Manage task · kill (task_abc12345)",
                tool_args: JSON.stringify({ action: "kill", task_id: "task_abc12345" }),
                tool_result:
                  "=== Task Killed (task_id: task_abc12345) ===\nStatus: killed | daemon=true | elapsed=5000ms | cwd='.'\nCommand: npm run dev",
                tool_status: "completed",
                duration_ms: 200,
                is_expanded: false,
              },
            ],
          },
        },
      ],
    },
  ];
  const killedExtracted = extractSummaryItemsFromMessages(killedItems);
  assert.deepEqual(killedExtracted.backgroundTasks, [
    { taskId: "task_abc12345", command: "npm run dev", status: "completed" },
  ]);
});
