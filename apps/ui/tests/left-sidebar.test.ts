/**
 * Comprehensive unit tests for the cross-surface Left Sidebar:
 * - Host-specific default modes & drawer states (`desktop`, `mobile`, `vscode`, `chrome`)
 * - Mobile Research-only guard (`canSwitchModeOnHost` / `appState.setActiveMode`)
 * - Session grouping & search filtering (`buildSidebarRenderModel`, `extractWorkspaceFolderName`)
 * - Mobile push-drawer horizontal swipe physics (`drawerGesture.ts`)
 * - Google auth (`auth.*`) & session lifecycle (`session.*`) over `left-sidebar/ipc.ts` + `mockTransport.ts`
 */

import assert from "node:assert/strict";
import test from "node:test";
import {
  clampDrawerProgress,
  resolveDrawerSnapTarget,
  shouldClaimHorizontalSwipe,
} from "../src/ts/left-sidebar/drawerGesture.js";
import {
  createSessionIpc,
  deleteSessionIpc,
  forkSessionIpc,
  getAuthStatusIpc,
  listSessionsIpc,
  moveSessionIpc,
  pinSessionIpc,
  renameSessionIpc,
  signInGoogleIpc,
  signOutGoogleIpc,
} from "../src/ts/left-sidebar/ipc.js";
import {
  buildSidebarRenderModel,
  extractWorkspaceFolderName,
  sidebarState,
} from "../src/ts/left-sidebar/state.js";
import { createMockTransport } from "../src/ts/shared/mockTransport.js";
import { resetRpcForTests, RpcClient } from "../src/ts/shared/rpc.js";
import { appState, canSwitchModeOnHost, resolveHostDefaults } from "../src/ts/shared/state.js";
import type { SessionSummary, StorageChangedNotification } from "../src/ts/shared/types.js";

test("resolveHostDefaults and initHostDefaults configure surface-specific mode and drawer state", () => {
  assert.deepEqual(resolveHostDefaults("desktop"), {
    hostKind: "desktop",
    sidebarOpen: true,
    activeMode: "research",
  });
  assert.deepEqual(resolveHostDefaults("mobile"), {
    hostKind: "mobile",
    sidebarOpen: false,
    activeMode: "research",
  });
  assert.deepEqual(resolveHostDefaults("vscode"), {
    hostKind: "vscode",
    sidebarOpen: false,
    activeMode: "work",
  });
  assert.deepEqual(resolveHostDefaults("chrome"), {
    hostKind: "chrome",
    sidebarOpen: false,
    activeMode: "work",
  });

  appState.resetForTests();
  appState.initHostDefaults("mobile");
  assert.equal(appState.getSidebarOpen(), false);
  assert.equal(appState.getActiveMode(), "research");

  // Switching to Work on Mobile intentionally does nothing until Remote Cockpit is built.
  assert.equal(canSwitchModeOnHost("mobile", "work"), false);
  assert.equal(appState.setActiveMode("work"), false);
  assert.equal(appState.getActiveMode(), "research");

  // Desktop can freely switch from default Research into Work and back.
  appState.initHostDefaults("desktop");
  assert.equal(appState.getSidebarOpen(), true);
  assert.equal(appState.getActiveMode(), "research");
  assert.equal(appState.setActiveMode("work"), true);
  assert.equal(appState.getActiveMode(), "work");

  // Library & Connectors sidebar top-action flags toggle cleanly and reset.
  assert.equal(appState.getLibraryOpen(), false);
  assert.equal(appState.toggleLibrary(), true);
  assert.equal(appState.getLibraryOpen(), true);

  assert.equal(appState.getConnectorsOpen(), false);
  assert.equal(appState.toggleConnectors(), true);
  assert.equal(appState.getConnectorsOpen(), true);

  appState.resetForTests();
  assert.equal(appState.getLibraryOpen(), false);
  assert.equal(appState.getConnectorsOpen(), false);
});

test("extractWorkspaceFolderName handles Windows and POSIX paths cleanly", () => {
  assert.equal(extractWorkspaceFolderName("D:\\Operon"), "Operon");
  assert.equal(extractWorkspaceFolderName("D:\\Projects\\nexus-app\\"), "nexus-app");
  assert.equal(extractWorkspaceFolderName("/home/dev/operon/"), "operon");
});

test("buildSidebarRenderModel groups Research, Projects, Chats, and Channels accurately", () => {
  const sample: SessionSummary[] = [
    {
      id: "res_1",
      mode: "research",
      channel: null,
      role: "owner",
      title: "Older Research",
      host: "desktop",
      workspace_dir: null,
      created_at: "2026-12-01T10:00:00Z",
      updated_at: "2026-12-01T10:00:00Z",
      message_count: 2,
      pinned: false,
      archived: false,
      content_hash: "h1",
    },
    {
      id: "res_2",
      mode: "research",
      channel: null,
      role: "owner",
      title: "Pinned Research",
      host: "mobile",
      workspace_dir: null,
      created_at: "2026-12-01T09:00:00Z",
      updated_at: "2026-12-01T09:00:00Z",
      message_count: 4,
      pinned: true,
      archived: false,
      content_hash: "h2",
    },
    {
      id: "wrk_proj",
      mode: "work",
      channel: null,
      role: "owner",
      title: "Build Left Sidebar",
      host: "vscode",
      workspace_dir: "D:\\Operon",
      created_at: "2026-12-02T10:00:00Z",
      updated_at: "2026-12-02T10:00:00Z",
      message_count: 5,
      pinned: false,
      archived: false,
      content_hash: "h3",
    },
    {
      id: "wrk_chat",
      mode: "work",
      channel: null,
      role: "owner",
      title: "Standalone Task",
      host: "desktop",
      workspace_dir: null,
      created_at: "2026-12-02T11:00:00Z",
      updated_at: "2026-12-02T11:00:00Z",
      message_count: 3,
      pinned: false,
      archived: false,
      content_hash: "h4",
    },
    {
      id: "chn_wa",
      mode: "work",
      channel: "whatsapp",
      role: "guest",
      title: "Client WhatsApp",
      host: null,
      workspace_dir: null,
      created_at: "2026-12-02T12:00:00Z",
      updated_at: "2026-12-02T12:00:00Z",
      message_count: 1,
      pinned: false,
      archived: false,
      content_hash: "h5",
    },
    {
      id: "wrk_archived",
      mode: "work",
      channel: null,
      role: "owner",
      title: "Archived Item",
      host: "desktop",
      workspace_dir: null,
      created_at: "2026-12-01T08:00:00Z",
      updated_at: "2026-12-01T08:00:00Z",
      message_count: 1,
      pinned: false,
      archived: true,
      content_hash: "h6",
    },
  ];

  const researchModel = buildSidebarRenderModel(sample, "research", "");
  assert.equal(researchModel.projects.length, 0);
  assert.deepEqual(
    researchModel.chats.map((s) => s.id),
    ["res_2", "res_1"],
  );

  const workModel = buildSidebarRenderModel(sample, "work", "");
  assert.equal(workModel.projects.length, 1);
  assert.equal(workModel.projects[0].name, "Operon");
  assert.equal(workModel.projects[0].sessions[0].id, "wrk_proj");
  assert.deepEqual(
    workModel.chats.map((s) => s.id),
    ["wrk_chat"],
  );
  assert.deepEqual(
    workModel.whatsapp.map((s) => s.id),
    ["chn_wa"],
  );

  const searchModel = buildSidebarRenderModel(sample, "work", "operon");
  assert.equal(searchModel.projects.length, 1);
  assert.equal(searchModel.chats.length, 0);
  assert.equal(searchModel.whatsapp.length, 0);

  sidebarState.resetForTests();
});

test("drawerGesture helpers reproduce Nexus PushDrawerScaffold swipe and snap physics", () => {
  assert.equal(shouldClaimHorizontalSwipe(22, 4), true);
  assert.equal(shouldClaimHorizontalSwipe(8, 30), false);
  assert.equal(shouldClaimHorizontalSwipe(5, 0), false);

  assert.equal(clampDrawerProgress(-0.4), 0);
  assert.equal(clampDrawerProgress(0.65), 0.65);
  assert.equal(clampDrawerProgress(1.8), 1);
  assert.equal(clampDrawerProgress(Number.NaN), 0);

  // Fast fling overrides midpoint progress.
  assert.equal(resolveDrawerSnapTarget(0.15, 500, false), true);
  assert.equal(resolveDrawerSnapTarget(0.85, -500, true), false);

  // Slow release snaps based on 0.45 threshold.
  assert.equal(resolveDrawerSnapTarget(0.5, 0, false), true);
  assert.equal(resolveDrawerSnapTarget(0.3, 0, false), false);
});

test("left-sidebar IPC covers Google sign-in/out dropup and all session context actions", async () => {
  const client = new RpcClient(createMockTransport("desktop"));
  resetRpcForTests(client);

  const notifications: StorageChangedNotification[] = [];
  const off = client.onNotification<StorageChangedNotification>("storage.changed", (params) => {
    notifications.push(params);
  });

  try {
    // 1. Google auth starts signed out, signs in to dummy profile, then signs out.
    const initialAuth = await getAuthStatusIpc();
    assert.equal(initialAuth.signed_in, false);
    assert.equal(initialAuth.account, null);

    const signedIn = await signInGoogleIpc();
    assert.equal(signedIn.signed_in, true);
    assert.ok(signedIn.account?.name);
    assert.ok(signedIn.account?.avatar_url.startsWith("data:image/svg+xml"));

    const signedOut = await signOutGoogleIpc();
    assert.equal(signedOut.signed_in, false);
    assert.equal(signedOut.account, null);

    // 2. Session lifecycle: create -> rename -> pin -> move -> fork -> delete.
    const created = await createSessionIpc("work", null, "Initial Draft");
    assert.ok(created.id.startsWith("wrk_"));
    assert.equal(created.workspace_dir, null);

    const renamed = await renameSessionIpc(created.id, "Renamed Draft");
    assert.equal(renamed.title, "Renamed Draft");

    const pinned = await pinSessionIpc(created.id, true);
    assert.equal(pinned.pinned, true);

    const moved = await moveSessionIpc(created.id, "D:\\Operon");
    assert.equal(moved.workspace_dir, "D:\\Operon");

    const forked = await forkSessionIpc(created.id);
    assert.notEqual(forked.id, created.id);
    assert.equal(forked.title, "Renamed Draft (Fork)");

    await deleteSessionIpc(created.id);
    await deleteSessionIpc(forked.id);

    const afterDelete = await listSessionsIpc("work");
    assert.equal(
      afterDelete.some((s) => s.id === created.id || s.id === forked.id),
      false,
    );

    await new Promise((resolve) => queueMicrotask(() => resolve(undefined)));
    assert.ok(notifications.length >= 6);
  } finally {
    off();
    resetRpcForTests(null);
  }
});
