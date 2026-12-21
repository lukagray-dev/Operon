/**
 * Comprehensive unit tests for the cross-surface Main Content Topbar:
 * - Surface & session visibility matrix (`desktop`, `mobile`, `vscode`, `chrome`)
 * - Mobile idle vs active controls
 * - `•••` overflow & capability flags (`Copy working directory`, `Open in`, `Move to project`)
 * - Floating menu & cascading submenu viewport clamping (`computeDropdownCoordinates`, `computeSubmenuCoordinates`)
 * - `formatSessionAsMarkdown` & `buildSessionDeeplink`
 * - `appState.overviewOpen` toggle & empty-session reset
 * - Topbar JSON-RPC 2.0 wrappers (`session.get`, `window.new`, `shell.open_in`)
 */

import assert from "node:assert/strict";
import { readFile } from "node:fs/promises";
import test from "node:test";
import {
  getSessionBundleIpc,
  openInAppIpc,
  openNewWindowIpc,
} from "../src/ts/main-content/topbar/ipc.js";
import {
  buildSessionDeeplink,
  buildTopbarDisplayModel,
  computeDropdownCoordinates,
  computeSubmenuCoordinates,
  formatSessionAsMarkdown,
  resolveTopbarNewChatTarget,
} from "../src/ts/main-content/topbar/state.js";
import { createMockTransport } from "../src/ts/shared/mockTransport.js";
import { resetRpcForTests, RpcClient } from "../src/ts/shared/rpc.js";
import { appState } from "../src/ts/shared/state.js";
import type { SessionBundle, SessionSummary } from "../src/ts/shared/types.js";

const SAMPLE_SESSIONS: SessionSummary[] = [
  {
    id: "res_01",
    mode: "research",
    connector_id: null,
    title: "Tauri IPC Latency Study",
    host: "mobile",
    workspace_dir: null,
    created_at: "2026-12-01T10:00:00Z",
    updated_at: "2026-12-01T10:05:00Z",
    message_count: 4,
    pinned: false,
    content_hash: "h1",
  },
  {
    id: "wrk_01",
    mode: "work",
    connector_id: null,
    title: "Build Shared Topbar",
    host: "desktop",
    workspace_dir: "D:\\Operon",
    created_at: "2026-12-02T10:00:00Z",
    updated_at: "2026-12-02T10:20:00Z",
    message_count: 8,
    pinned: true,
    content_hash: "h2",
  },
  {
    id: "chn_01",
    mode: "work",
    connector_id: "mcp_telegram",
    title: "Mobile Check-in (Telegram)",
    host: null,
    workspace_dir: null,
    created_at: "2026-12-03T09:00:00Z",
    updated_at: "2026-12-03T09:10:00Z",
    message_count: 2,
    pinned: false,
    content_hash: "h3",
  },
];

test("buildTopbarDisplayModel enforces Desktop empty vs active session rules", () => {
  appState.resetForTests();
  appState.initHostDefaults("desktop");

  // Idle (no session opened): left shows nothing; right shows only Right Sidebar.
  const idle = buildTopbarDisplayModel(appState.getSnapshot(), SAMPLE_SESSIONS);
  assert.equal(idle.hasActiveSession, false);
  assert.equal(idle.showLeftTitle, false);
  assert.equal(idle.showMoreButton, false);
  assert.equal(idle.showSettingsButton, false);
  assert.equal(idle.showNewChatButton, false);
  assert.equal(idle.showShareButton, false);
  assert.equal(idle.showSummaryButton, false);
  assert.equal(idle.showRightSidebarButton, true);

  // Active Work session with workspace_dir: shows title + More, Share, Summary, Right Sidebar.
  appState.setActiveMode("work");
  appState.selectSession("wrk_01", "D:\\Operon");
  appState.setOverviewOpen(true);

  const active = buildTopbarDisplayModel(appState.getSnapshot(), SAMPLE_SESSIONS);
  assert.equal(active.hasActiveSession, true);
  assert.equal(active.showLeftTitle, true);
  assert.equal(active.sessionTitle, "Build Shared Topbar");
  assert.equal(active.showMoreButton, true);
  assert.equal(active.showShareButton, true);
  assert.equal(active.showSummaryButton, true);
  assert.equal(active.showRightSidebarButton, true);
  assert.equal(active.showNewChatButton, false);
  assert.equal(active.summaryActive, true);
  assert.equal(active.overflowShareInMore, false);
  assert.equal(active.overflowSummaryInMore, false);
  assert.equal(active.canCopyWorkingDir, true);
  assert.equal(active.canOpenIn, true);
  assert.equal(active.canOpenWorkspaceTargets, true);
  assert.equal(active.canMoveToProject, true);

  appState.resetForTests();
});

test("the shared topbar places the two control sections side by side", async () => {
  const page = await readFile(new URL("../../src/index.html", import.meta.url), "utf8");
  const header = page.match(/<header id="main-content-topbar"[^>]*>([\s\S]*?)<\/header>/)?.[1];
  assert.ok(header);
  assert.match(
    header,
    /class="topbar-left-section"[\s\S]*?<\/div>\s*(?:<!--[\s\S]*?-->\s*|<div id="remote-status-bar"[^>]*><\/div>\s*)*<div id="topbar-right-section"/,
  );
});

test("buildTopbarDisplayModel keeps mobile titles hidden in idle and active sessions", () => {
  appState.resetForTests();
  appState.initHostDefaults("mobile");

  // Idle: the center is empty and the right capsule shows Settings and New Chat.
  const idle = buildTopbarDisplayModel(appState.getSnapshot(), SAMPLE_SESSIONS);
  assert.equal(idle.showLeftTitle, false);
  assert.equal(idle.showMoreButton, false);
  assert.equal(idle.showSettingsButton, true);
  assert.equal(idle.showNewChatButton, true);
  assert.equal(idle.showRightSidebarButton, false);

  // Active Research session on Mobile: Summary requires a connected cockpit on mobile.
  appState.selectSession("res_01", null);
  const active = buildTopbarDisplayModel(appState.getSnapshot(), SAMPLE_SESSIONS);
  assert.equal(active.showLeftTitle, false);
  assert.equal(active.sessionTitle, "Tauri IPC Latency Study");
  assert.equal(active.showMoreButton, true);
  assert.equal(active.showSettingsButton, false);
  assert.equal(active.showNewChatButton, true);
  assert.equal(active.showShareButton, false);
  assert.equal(active.showSummaryButton, false);
  assert.equal(active.showRightSidebarButton, false);
  assert.equal(active.overflowShareInMore, true);
  assert.equal(active.overflowSummaryInMore, false);
  assert.equal(active.overflowRightSidebarInMore, true);
  assert.equal(active.overflowSettingsInMore, true);
  assert.equal(active.canOpenIn, false);
  assert.equal(active.canCopyWorkingDir, false);
  assert.equal(active.canMoveToProject, false);

  // Connected Mobile Remote Control in Work mode enables Summary inside `•••`.
  appState.setRemoteStatus({ connected: true, deviceId: "dev_desk_1" });
  appState.setActiveMode("work");
  appState.selectSession("wrk_01", "D:\\Operon");
  const mobileRemoteWork = buildTopbarDisplayModel(appState.getSnapshot(), SAMPLE_SESSIONS);
  assert.equal(mobileRemoteWork.showSummaryButton, false);
  assert.equal(mobileRemoteWork.overflowSummaryInMore, true);
  assert.equal(mobileRemoteWork.showLeftTitle, false);

  // Closing a Work session clears the title without exposing a mode label.
  appState.selectSession(null, null);
  const workIdle = buildTopbarDisplayModel(appState.getSnapshot(), SAMPLE_SESSIONS);
  assert.equal(workIdle.showLeftTitle, false);
  assert.equal(workIdle.showSettingsButton, true);

  appState.resetForTests();
});

test("buildTopbarDisplayModel enforces VS Code & Chrome surface rules", () => {
  // VS Code hosts New Conversation & Settings in its view titlebar and omits Open in from `•••`.
  appState.resetForTests();
  appState.initHostDefaults("vscode");

  const vsIdle = buildTopbarDisplayModel(appState.getSnapshot(), SAMPLE_SESSIONS);
  assert.equal(vsIdle.showLeftTitle, false);
  assert.equal(vsIdle.showMoreButton, false);
  assert.equal(vsIdle.showSettingsButton, false);
  assert.equal(vsIdle.showNewChatButton, false);
  assert.equal(vsIdle.showRightSidebarButton, true);
  assert.equal(vsIdle.showShareButton, false);
  assert.equal(vsIdle.showSummaryButton, false);

  appState.selectSession("wrk_01", "D:\\Operon");
  const vsActive = buildTopbarDisplayModel(appState.getSnapshot(), SAMPLE_SESSIONS);
  assert.equal(vsActive.showLeftTitle, true);
  assert.equal(vsActive.showSummaryButton, true);
  assert.equal(vsActive.showMoreButton, true);
  assert.equal(vsActive.showSettingsButton, false);
  assert.equal(vsActive.showNewChatButton, false);
  assert.equal(vsActive.showRightSidebarButton, true);
  assert.equal(vsActive.overflowShareInMore, true);
  assert.equal(vsActive.overflowSummaryInMore, false);
  assert.equal(vsActive.overflowRightSidebarInMore, false);
  assert.equal(vsActive.canOpenIn, false);
  assert.equal(vsActive.canOpenWorkspaceTargets, false);
  assert.equal(vsActive.canCopyWorkingDir, true);
  assert.equal(vsActive.canMoveToProject, true);

  // Chrome keeps Settings & New Chat in the topbar, and shows the Summary once a session opens.
  appState.resetForTests();
  appState.initHostDefaults("chrome");

  const idle = buildTopbarDisplayModel(appState.getSnapshot(), SAMPLE_SESSIONS);
  assert.equal(idle.showLeftTitle, false);
  assert.equal(idle.showMoreButton, false);
  assert.equal(idle.showSettingsButton, true);
  assert.equal(idle.showNewChatButton, true);
  assert.equal(idle.showRightSidebarButton, true);
  assert.equal(idle.showShareButton, false);
  assert.equal(idle.showSummaryButton, false);

  // Research sessions expose the Summary and hide the Open in action.
  appState.setActiveMode("research");
  appState.selectSession("res_01", null);
  const researchActive = buildTopbarDisplayModel(appState.getSnapshot(), SAMPLE_SESSIONS);
  assert.equal(researchActive.showLeftTitle, true);
  assert.equal(researchActive.showMoreButton, true);
  assert.equal(researchActive.showNewChatButton, true);
  assert.equal(researchActive.showRightSidebarButton, true);
  assert.equal(researchActive.overflowShareInMore, true);
  assert.equal(researchActive.overflowSummaryInMore, false);
  assert.equal(researchActive.overflowRightSidebarInMore, false);
  assert.equal(researchActive.canOpenIn, false);
  assert.equal(researchActive.showSummaryButton, true);
  assert.equal(researchActive.canOpenWorkspaceTargets, false);
  assert.equal(researchActive.canCopyWorkingDir, false);
  assert.equal(researchActive.canMoveToProject, false);

  // Connector sessions block Move to project.
  appState.setActiveMode("work");
  appState.selectSession("chn_01", null);
  const connectorActive = buildTopbarDisplayModel(appState.getSnapshot(), SAMPLE_SESSIONS);
  assert.equal(connectorActive.overflowSummaryInMore, false);
  assert.equal(connectorActive.canMoveToProject, false);

  appState.resetForTests();
});

test("the summary opens by default per session and respects an explicit dismissal", () => {
  appState.resetForTests();
  try {
    assert.equal(appState.getOverviewOpen(), false);
    appState.selectSession("wrk_01", "D:\\Operon");
    assert.equal(appState.getOverviewOpen(), true);
    assert.equal(appState.toggleOverview(), false);
    appState.selectSession("wrk_01", "D:\\Other");
    assert.equal(appState.getOverviewOpen(), false);

    appState.setActiveMode("research");
    appState.selectSession("res_01", null);
    assert.equal(appState.getOverviewOpen(), true);
    appState.selectSession(null, null);
    assert.equal(appState.getOverviewOpen(), false);
  } finally {
    appState.resetForTests();
  }
});

test("formatSessionAsMarkdown and buildSessionDeeplink produce spec-compliant output", () => {
  assert.equal(buildSessionDeeplink("wrk_01"), "operon://session/wrk_01");

  const bundle: SessionBundle = {
    version: 1,
    id: "res_01",
    title: "Liquid Glass Spec",
    mode: "research",
    host: "desktop",
    connector_id: null,
    workspace_dir: null,
    created_at: "2026-12-01T10:00:00Z",
    updated_at: "2026-12-01T10:05:00Z",
    sources: [{ index: 1, title: "Operon Docs", url: "https://example.com/docs" }],
    todos: [{ id: "t1", content: "Verify layout", status: "completed" }],
    messages: [
      {
        id: "m0",
        role: "system",
        kind: "turn_timestamp",
        timestamp: "2026-12-01T10:00:00Z",
        content: [{ type: "text", text: "> Date & Time: 2026-12-01" }],
      },
      {
        id: "m1",
        role: "user",
        kind: "message",
        timestamp: "2026-12-01T10:00:01Z",
        content: [{ type: "text", text: "Summarize tokens." }],
      },
      {
        id: "m2",
        role: "assistant",
        kind: "message",
        timestamp: "2026-12-01T10:00:05Z",
        content: [
          { type: "thinking", text: "Checking CSS variables" },
          { type: "text", text: "Tokens live in `tokens.css` [[1]]." },
        ],
      },
    ],
  };

  const md = formatSessionAsMarkdown(bundle);
  assert.ok(md.includes("# Liquid Glass Spec"));
  assert.ok(md.includes("- **Mode:** AI Research"));
  assert.ok(!md.includes("> Date & Time:"), "turn_timestamp should be omitted");
  assert.ok(md.includes("## User\n\nSummarize tokens."));
  assert.ok(md.includes("Tokens live in `tokens.css` [[1]]."));
  assert.ok(md.includes("1. [Operon Docs](https://example.com/docs)"));
  assert.ok(md.includes("- [x] Verify layout"));
});

test("computeDropdownCoordinates and computeSubmenuCoordinates clamp inside wide and narrow viewports", () => {
  const wideDrop = computeDropdownCoordinates(
    { left: 1080, right: 1110, top: 42, bottom: 72 },
    200,
    280,
    1280,
    800,
  );
  assert.equal(wideDrop.left, 910);
  assert.equal(wideDrop.top, 78);

  // On a wide desktop viewport, submenu opens cleanly to the left of the parent dropdown.
  const wideSub = computeSubmenuCoordinates(
    { top: 180, bottom: 210 },
    { left: 910, right: 1110 },
    192,
    150,
    1280,
    800,
  );
  assert.equal(wideSub.left, 712);
  assert.equal(wideSub.top, 176);

  // On a narrow 320px Chrome side panel, submenu clamps strictly inside [8, 320 - 192 - 8].
  const narrowSub = computeSubmenuCoordinates(
    { top: 200, bottom: 230 },
    { left: 112, right: 312 },
    192,
    150,
    320,
    600,
  );
  assert.ok(narrowSub.left >= 8);
  assert.ok(narrowSub.left + 192 <= 312);
});

test("Topbar IPC wrappers integrate cleanly with RpcClient and mockTransport", async () => {
  const client = new RpcClient(createMockTransport("desktop"));
  resetRpcForTests(client);

  try {
    const bundle = await getSessionBundleIpc("wrk_01J9X9A1B2C3D4E5F6G7H8J9K0");
    assert.equal(bundle.id, "wrk_01J9X9A1B2C3D4E5F6G7H8J9K0");
    assert.ok(bundle.messages.length >= 2);

    await openNewWindowIpc();
    await openInAppIpc("vscode", "D:\\Operon");
    await assert.rejects(() => openInAppIpc("vscode", "  "), /RPC -32602/);
  } finally {
    resetRpcForTests(null);
  }
});

test("resolveTopbarNewChatTarget enforces VS Code project-first vs Desktop/Chrome/Mobile non-project rules", () => {
  // 1. VS Code with an open folder starts new conversations under that project even if viewing a standalone chat.
  appState.resetForTests();
  appState.initHostDefaults("vscode", "workspace", null, "D:\\VsProject");
  appState.setActiveMode("work");
  appState.selectSession("chn_01", null);
  assert.deepEqual(resolveTopbarNewChatTarget(appState.getSnapshot(), SAMPLE_SESSIONS), {
    mode: "work",
    workspaceDir: "D:\\VsProject",
  });

  // VS Code with NO folder open starts a non-project chat even if an older project session was opened.
  appState.setHostWorkspaceDir(null);
  appState.selectSession("wrk_01", "D:\\Operon");
  assert.deepEqual(resolveTopbarNewChatTarget(appState.getSnapshot(), SAMPLE_SESSIONS), {
    mode: "work",
    workspaceDir: null,
  });

  // VS Code in Research mode starts a non-project Research thread.
  appState.setHostWorkspaceDir("D:\\VsProject");
  appState.setActiveMode("research");
  assert.deepEqual(resolveTopbarNewChatTarget(appState.getSnapshot(), SAMPLE_SESSIONS), {
    mode: "research",
    workspaceDir: null,
  });

  // 2. Desktop & Chrome & Mobile top-level new chat ALWAYS start non-project chats even when a project session is open.
  for (const host of ["desktop", "chrome", "mobile"] as const) {
    appState.resetForTests();
    appState.initHostDefaults(host);
    if (host === "mobile") {
      appState.setRemoteStatus({ connected: true, deviceId: "dev_desk_1" });
    }
    appState.setActiveMode("work");
    appState.selectSession("wrk_01", "D:\\Operon");
    assert.deepEqual(resolveTopbarNewChatTarget(appState.getSnapshot(), SAMPLE_SESSIONS), {
      mode: "work",
      workspaceDir: null,
    });

    appState.setActiveMode("research");
    assert.deepEqual(resolveTopbarNewChatTarget(appState.getSnapshot(), SAMPLE_SESSIONS), {
      mode: "research",
      workspaceDir: null,
    });
  }

  appState.resetForTests();
});
