/**
 * Comprehensive unit tests for the cross-surface Session Summary / Overview Panel:
 * - Surface & mode eligibility (`desktop` Work vs Research, `mobile` Remote Cockpit
 *   connected vs disconnected vs Research, `vscode` & `chrome` always hidden)
 * - Docked vs Floating threshold resolution on Desktop and 50% bottom-sheet on Mobile
 * - Automatic `overviewOpen` reset on Research switch, session clear, or Mobile disconnect
 * - Navigation actions (`Review`, `Files`, `Terminal`, `Side Chat`) routing to `appState`
 * - Pure extraction of `Artifacts` and `Media` (and modified files / commands) from transcripts
 * - Mobile predictive back integration (`mobileNav.ts`)
 */

import assert from "node:assert/strict";
import test from "node:test";
import { mapSessionBundleToUiItems } from "../src/ts/main-content/messages/shared/state.js";
import {
  buildSummaryPanelDisplayModel,
  extractSummaryItemsFromMessages,
  formatMediaSizeLabel,
  isSummaryPanelEligible,
  resolveSummaryPanelLayoutMode,
  SUMMARY_DOCK_MIN_STAGE_WIDTH_PX,
} from "../src/ts/main-content/summary-panel/state.js";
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

test("isSummaryPanelEligible allows only Desktop Work and connected Mobile Remote Work", () => {
  appState.resetForTests();

  // 1. Desktop: denied when idle or in Research mode; allowed in Work mode with session.
  appState.initHostDefaults("desktop");
  assert.equal(isSummaryPanelEligible(appState.getSnapshot(), SAMPLE_SESSIONS), false);

  appState.selectSession("res_01", null);
  assert.equal(isSummaryPanelEligible(appState.getSnapshot(), SAMPLE_SESSIONS), false);

  appState.setActiveMode("work");
  appState.selectSession("wrk_01", "D:\\Operon");
  assert.equal(isSummaryPanelEligible(appState.getSnapshot(), SAMPLE_SESSIONS), true);

  // Switching back to Research mode automatically closes overviewOpen.
  appState.setOverviewOpen(true);
  appState.setActiveMode("research");
  assert.equal(appState.getOverviewOpen(), false);
  assert.equal(isSummaryPanelEligible(appState.getSnapshot(), SAMPLE_SESSIONS), false);

  // 2. Mobile: denied in Research and disconnected Work; allowed when Remote Cockpit connected.
  appState.resetForTests();
  appState.initHostDefaults("mobile");
  appState.setActiveMode("work");
  appState.selectSession("wrk_01", "D:\\Operon");
  assert.equal(isSummaryPanelEligible(appState.getSnapshot(), SAMPLE_SESSIONS), false);

  appState.setRemoteStatus({ connected: true, deviceId: "dev_desk_1" });
  assert.equal(isSummaryPanelEligible(appState.getSnapshot(), SAMPLE_SESSIONS), true);

  appState.setOverviewOpen(true);
  appState.setRemoteStatus({ connected: false, deviceId: null });
  assert.equal(appState.getOverviewOpen(), false);
  assert.equal(isSummaryPanelEligible(appState.getSnapshot(), SAMPLE_SESSIONS), false);

  // 3. VS Code & Chrome: always disallowed even in Work mode with an active Work session.
  for (const host of ["vscode", "chrome"] as const) {
    appState.resetForTests();
    appState.initHostDefaults(host);
    appState.setActiveMode("work");
    appState.selectSession("wrk_01", "D:\\Operon");
    assert.equal(isSummaryPanelEligible(appState.getSnapshot(), SAMPLE_SESSIONS), false);
  }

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

    // Build full display model and verify exact 4 nav rows (Review, Files, Terminal, Side Chat).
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
      ["Review", "Files", "Terminal", "Side Chat"],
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
