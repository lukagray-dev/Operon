/**
 * Comprehensive unit tests for:
 * - JSON-RPC 2.0 notification fan-out & unsubscribe cleanup (`RpcClient.onNotification`)
 * - `?mock=1` stateful in-memory transport (`createMockTransport` & `createHostTransport`)
 * - Shared reactive UI state (`appState` View & Mode states)
 * - Desktop-only Titlebar surface gating, pointer drag/maximize classification,
 *   menu click/hover state transitions, and `titlebar/ipc.ts` roundtrips.
 */

import assert from "node:assert/strict";
import test from "node:test";
import { createMockTransport } from "../src/ts/shared/mockTransport.js";
import {
  createHostTransport,
  resetRpcForTests,
  RpcClient,
  type RawRpcTransport,
} from "../src/ts/shared/rpc.js";
import { appState } from "../src/ts/shared/state.js";
import type { SessionSummary, StorageChangedNotification } from "../src/ts/shared/types.js";
import { classifyTitlebarPointerDown } from "../src/ts/titlebar/actions.js";
import {
  closeWindowIpc,
  createNewSessionIpc,
  exitApplicationIpc,
  isWindowMaximizedIpc,
  minimizeWindowIpc,
  openExternalUrlIpc,
  startWindowDraggingIpc,
  toggleMaximizeWindowIpc,
} from "../src/ts/titlebar/ipc.js";
import {
  resolveMenuTriggerClick,
  resolveMenuTriggerHover,
} from "../src/ts/titlebar/menu.js";
import { initTitlebar } from "../src/ts/titlebar/titlebar.js";

test("RpcClient.onNotification filters by method, ignores non-notifications, and cleans up", () => {
  let pushRaw: ((raw: string) => void) | null = null;
  let unsubscribed = false;

  const transport: RawRpcTransport = {
    label: "stream-test",
    async sendRaw(): Promise<string> {
      return "{}";
    },
    onNotification(handler) {
      pushRaw = handler;
      return () => {
        unsubscribed = true;
        pushRaw = null;
      };
    },
  };

  const client = new RpcClient(transport);
  const receivedStorage: StorageChangedNotification[] = [];

  const off = client.onNotification<StorageChangedNotification>("storage.changed", (params) => {
    receivedStorage.push(params);
  });

  assert.ok(pushRaw !== null, "transport subscription should be registered");
  const emit = pushRaw as (raw: string) => void;

  // Should ignore invalid JSON, messages with a request id, and unrelated methods.
  emit("{malformed");
  emit(JSON.stringify({ jsonrpc: "2.0", id: 9, method: "storage.changed", params: {} }));
  emit(JSON.stringify({ jsonrpc: "2.0", method: "session.event", params: { type: "Done" } }));

  // Valid push notification matching subscribed method.
  emit(
    JSON.stringify({
      jsonrpc: "2.0",
      method: "storage.changed",
      params: { paths: ["~/.operon/index.json"], scopes: ["index"] },
    }),
  );

  assert.equal(receivedStorage.length, 1);
  assert.deepEqual(receivedStorage[0].scopes, ["index"]);

  off();
  assert.equal(unsubscribed, true);
});

test("createMockTransport handles window chrome RPCs, session creation, and storage.changed", async () => {
  const client = new RpcClient(createMockTransport("desktop"));
  const notifications: StorageChangedNotification[] = [];
  const off = client.onNotification<StorageChangedNotification>("storage.changed", (params) => {
    notifications.push(params);
  });

  const ping = await client.call<{ ok: boolean; version: string }>("system.ping");
  assert.equal(ping.ok, true);

  const info = await client.call<{ capabilities: { has_channels: boolean } }>("system.info");
  assert.equal(info.capabilities.has_channels, true);

  // Window maximize state flips deterministically in mock memory.
  const initialMax = await client.call<{ maximized: boolean }>("window.is_maximized");
  assert.equal(initialMax.maximized, false);

  const afterMax = await client.call<{ maximized: boolean }>("window.toggle_maximize");
  assert.equal(afterMax.maximized, true);

  const queriedMax = await client.call<{ maximized: boolean }>("window.is_maximized");
  assert.equal(queriedMax.maximized, true);

  // Creating a Research session generates `res_` id with null workspace_dir and emits notification.
  const created = await client.call<{ session: SessionSummary }>("session.create", {
    mode: "research",
    workspace_dir: "D:\\ShouldBeIgnored",
  });
  assert.ok(created.session.id.startsWith("res_"));
  assert.equal(created.session.mode, "research");
  assert.equal(created.session.workspace_dir, null);

  // Wait one microtask tick for queued `storage.changed` notification.
  await new Promise((resolve) => queueMicrotask(() => resolve(undefined)));
  assert.equal(notifications.length, 1);
  assert.deepEqual(notifications[0].paths, ["~/.operon/index.json"]);

  // Unknown RPC methods still surface canonical -32601 errors.
  await assert.rejects(() => client.call("nonexistent.method"), /RPC -32601/);

  // Empty URL validation surfaces -32602.
  await assert.rejects(() => client.call("shell.open_external", { url: "  " }), /RPC -32602/);

  off();
});

test("createHostTransport activates mockTransport when ?mock=1 is in location.search", () => {
  const originalLocation = (globalThis as { location?: unknown }).location;
  try {
    (globalThis as { location?: { search: string } }).location = {
      search: "?host=desktop&mock=1",
    };
    const transport = createHostTransport("desktop");
    assert.equal(transport.label, "Mock Transport (desktop)");
  } finally {
    if (typeof originalLocation === "undefined") {
      delete (globalThis as { location?: unknown }).location;
    } else {
      (globalThis as { location?: unknown }).location = originalLocation;
    }
  }
});

test("appState tracks View panel toggles, Mode switching, and notifies only on real changes", () => {
  appState.resetForTests();
  let notifications = 0;
  const unsubscribe = appState.subscribe(() => {
    notifications += 1;
  });

  // Setting identical value does not trigger redundant renders.
  appState.setSidebarOpen(true);
  assert.equal(notifications, 0);

  assert.equal(appState.toggleSidebar(), false);
  assert.equal(appState.toggleRightSidebar(), true);
  assert.equal(appState.toggleGitDiff(), true);
  assert.equal(appState.toggleTerminal(), true);
  assert.equal(appState.setActiveMode("work"), true);
  appState.setActiveMenu("mode");

  const snap = appState.getSnapshot();
  assert.equal(snap.sidebarOpen, false);
  assert.equal(snap.rightSidebarOpen, true);
  assert.equal(snap.gitDiffOpen, true);
  assert.equal(snap.terminalOpen, true);
  assert.equal(snap.activeMode, "work");
  assert.equal(snap.activeMenu, "mode");
  assert.equal(notifications, 6);

  unsubscribe();
  appState.resetForTests();
});

test("initTitlebar skips initialization on Mobile, VS Code, and Chrome surfaces", () => {
  assert.equal(initTitlebar("mobile"), false);
  assert.equal(initTitlebar("vscode"), false);
  assert.equal(initTitlebar("chrome"), false);
});

test("classifyTitlebarPointerDown separates single-click drag from double-click maximize", () => {
  // Single left-click on drag spacer starts dragging.
  assert.equal(classifyTitlebarPointerDown(0, 1, false, true), "drag");
  // Double click toggles maximize without initiating drag (prevents Windows Aero Snap tear-off).
  assert.equal(classifyTitlebarPointerDown(0, 2, false, true), "toggle-maximize");
  assert.equal(classifyTitlebarPointerDown(0, 4, false, true), "toggle-maximize");
  // Right/middle clicks, buttons, or non-drag zones are ignored.
  assert.equal(classifyTitlebarPointerDown(2, 1, false, true), "ignore");
  assert.equal(classifyTitlebarPointerDown(0, 1, true, true), "ignore");
  assert.equal(classifyTitlebarPointerDown(0, 1, false, false), "ignore");
});

test("resolveMenuTriggerClick and resolveMenuTriggerHover manage all 5 titlebar menus", () => {
  assert.equal(resolveMenuTriggerClick(null, "file"), "file");
  assert.equal(resolveMenuTriggerClick("file", "file"), null);
  assert.equal(resolveMenuTriggerClick("file", "mode"), "mode");
  assert.equal(resolveMenuTriggerClick(null, "unknown"), null);

  // Hovering only switches menus when one is already open.
  assert.equal(resolveMenuTriggerHover(null, "view"), null);
  assert.equal(resolveMenuTriggerHover("file", "view"), "view");
  assert.equal(resolveMenuTriggerHover("view", "help"), "help");
});

test("titlebar IPC wrappers integrate cleanly with RpcClient and mockTransport", async () => {
  const client = new RpcClient(createMockTransport("desktop"));
  resetRpcForTests(client);

  try {
    assert.equal(await isWindowMaximizedIpc(), false);
    assert.equal(await toggleMaximizeWindowIpc(), true);
    assert.equal(await isWindowMaximizedIpc(), true);

    await minimizeWindowIpc();
    await startWindowDraggingIpc();
    await openExternalUrlIpc("https://github.com/lukagray-dev/Operon");

    const workSession = await createNewSessionIpc("work", "D:\\Operon");
    assert.ok(workSession.id.startsWith("wrk_"));
    assert.equal(workSession.workspace_dir, "D:\\Operon");

    await closeWindowIpc();
    await exitApplicationIpc();
  } finally {
    resetRpcForTests(null);
  }
});
