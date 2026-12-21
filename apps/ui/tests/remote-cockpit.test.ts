/**
 * Unit tests for full AnyDesk-style P2P WebRTC Remote Control UI state,
 * Work-mode hiding/unlocking on Mobile, green border indicator, and `mockTransport`.
 */

import assert from "node:assert/strict";
import test from "node:test";

import { shouldShowEmptyState } from "../src/ts/main-content/empty-state/state.js";
import { buildRightSidebarDisplayModel } from "../src/ts/right-sidebar/state.js";
import {
  buildRemoteCockpitDisplayModel,
  isMobileRemoteDisconnected,
  isRemoteBorderActive,
} from "../src/ts/remote/state.js";
import { openHostLink } from "../src/ts/shared/links.js";
import { resolveMobileBackAction } from "../src/ts/shared/mobileNav.js";
import { createMockTransport } from "../src/ts/shared/mockTransport.js";
import { RpcClient, resetRpcForTests } from "../src/ts/shared/rpc.js";
import { appState, getEffectiveHostKind } from "../src/ts/shared/state.js";
import type {
  AuthStatusResult,
  RemoteConnectResult,
  RemoteDevicesResult,
  RemoteStatusResult,
  SyncNowResult,
} from "../src/ts/shared/types.js";

test("Mobile hides Work mode until connected and opens dedicated Remote page with Android Back", () => {
  appState.resetForTests();
  appState.initHostDefaults("mobile");

  // Disconnected Mobile: Work mode completely blocked and hidden; no green border.
  assert.equal(isMobileRemoteDisconnected(appState.getSnapshot()), true);
  assert.equal(appState.setActiveMode("work"), false);
  assert.equal(appState.getActiveMode(), "research");
  assert.equal(isRemoteBorderActive(appState.getSnapshot()), false);
  assert.equal(buildRemoteCockpitDisplayModel(appState.getSnapshot()).showWorkModeOption, false);
  assert.equal(buildRemoteCockpitDisplayModel(appState.getSnapshot()).showRemotePage, false);
  assert.equal(shouldShowEmptyState(appState.getSnapshot(), []), true);

  // Open dedicated Remote page -> signed_out, hides empty state, Android Back closes it.
  appState.setRemotePageOpen(true);
  const signedOutModel = buildRemoteCockpitDisplayModel(appState.getSnapshot());
  assert.equal(signedOutModel.viewKind, "signed_out");
  assert.equal(signedOutModel.showRemotePage, true);
  assert.equal(shouldShowEmptyState(appState.getSnapshot(), []), false);
  assert.equal(
    resolveMobileBackAction({
      hasDialog: false,
      hasPopover: false,
      snapshot: appState.getSnapshot(),
    }),
    "remote_page",
  );

  // Sign in -> device_picker listing Desktop, VS Code, Chrome.
  appState.setAuthAccount({
    sub: "sub_1",
    email: "alex@operon.dev",
    name: "Alex Mercer",
    avatar_url: "",
  });
  appState.setRemoteDevices([
    {
      device_id: "dev_desktop_01",
      peer_key: "dev_desktop_01_desktop",
      name: "Workstation",
      host: "desktop",
      workspace_dir: "D:\\Operon",
      online: true,
    },
    {
      device_id: "dev_chrome_03",
      peer_key: "dev_chrome_03_chrome",
      name: "Workstation Chrome",
      host: "chrome",
      online: true,
    },
  ]);
  assert.equal(buildRemoteCockpitDisplayModel(appState.getSnapshot()).viewKind, "device_picker");

  // Connect -> close Remote page, unlock Work mode, show connected banner & green border!
  appState.setRemoteStatus({
    connected: true,
    deviceId: "dev_desktop_01",
    device: appState.getRemoteStatus().devices[0],
  });
  appState.setRemotePageOpen(false);
  const connected = buildRemoteCockpitDisplayModel(appState.getSnapshot());
  assert.equal(connected.viewKind, "connected");
  assert.equal(connected.showWorkModeOption, true);
  assert.equal(connected.showConnectedBanner, true);
  assert.equal(connected.remoteBorderActive, true);
  assert.equal(appState.setActiveMode("work"), true);
  assert.equal(appState.getActiveMode(), "work");

  // Disconnect -> automatically drop back to Research mode and remove green border & Work option.
  appState.setRemoteStatus({ connected: false, deviceId: null, device: null });
  assert.equal(appState.getActiveMode(), "research");
  assert.equal(isRemoteBorderActive(appState.getSnapshot()), false);
  assert.equal(buildRemoteCockpitDisplayModel(appState.getSnapshot()).showWorkModeOption, false);
});

test("Desktop host shows green border outline strictly when controlled by Mobile", () => {
  appState.resetForTests();
  appState.initHostDefaults("desktop");
  assert.equal(isRemoteBorderActive(appState.getSnapshot()), false);
  assert.equal(buildRemoteCockpitDisplayModel(appState.getSnapshot()).showWorkModeOption, true);

  appState.setRemoteControlled(true);
  assert.equal(isRemoteBorderActive(appState.getSnapshot()), true);

  appState.setRemoteControlled(false);
  assert.equal(isRemoteBorderActive(appState.getSnapshot()), false);
});

test("mockTransport exposes desktop/vscode/chrome with peer_key and full remote RPCs", async () => {
  const client = new RpcClient(createMockTransport("mobile"));

  const signedIn = await client.call<AuthStatusResult>("auth.signin", {});
  assert.equal(signedIn.signed_in, true);

  const synced = await client.call<SyncNowResult>("sync.now", {});
  assert.equal(synced.ok, true);

  const devices = await client.call<RemoteDevicesResult>("remote.devices", {});
  assert.equal(devices.devices.length, 3);
  assert.equal(devices.devices[0].peer_key, "dev_desktop_01_desktop");
  assert.equal(devices.devices[1].host, "vscode");
  assert.equal(devices.devices[2].host, "chrome");

  const connected = await client.call<RemoteConnectResult>("remote.connect", {
    device_id: "dev_desktop_01_desktop",
  });
  assert.equal(connected.connected, true);
  assert.equal(connected.device_id, "dev_desktop_01");

  const status = await client.call<RemoteStatusResult>("remote.status", {});
  assert.equal(status.connected, true);
  assert.equal(status.transport, "webrtc");
  assert.equal(status.p2p_configured, true);

  const uiSync = await client.call<{ ok: boolean }>("remote.ui_sync", {
    active_mode: "work",
    settings_open: false,
    overview_open: true,
    right_sidebar_open: true,
    right_sidebar_tab: "review",
    auto_approve: true,
    origin: "client",
    seq: 1,
  });
  assert.equal(uiSync.ok, true);

  const liveEvent = await client.call<{ ok: boolean }>("remote.live_event", {
    kind: "draft_text",
    text: "hello desktop",
    origin: "client",
  });
  assert.equal(liveEvent.ok, true);

  const disconnected = await client.call<RemoteStatusResult>("remote.disconnect", {});
  assert.equal(disconnected.connected, false);
});

test("connected Mobile adopts remote host kind for Right Sidebar and Summary actions", () => {
  appState.resetForTests();
  appState.initHostDefaults("mobile");
  assert.equal(appState.getEffectiveHostKind(), "mobile");

  appState.setRemoteStatus({
    connected: true,
    deviceId: "dev_desk_1",
    device: {
      device_id: "dev_desk_1",
      peer_key: "dev_desk_1_desktop",
      name: "Workstation",
      host: "desktop",
      online: true,
    },
  });
  assert.equal(appState.getEffectiveHostKind(), "desktop");

  appState.setRemoteStatus({ connected: false, deviceId: null, device: null });
  assert.equal(appState.getEffectiveHostKind(), "mobile");
  assert.equal(getEffectiveHostKind(appState.getSnapshot()), "mobile");
});

test("openHostLink routes to remote host when connected and honors localOnly for Settings/About", async () => {
  const calls: Array<{ method: string; params: Record<string, unknown> }> = [];
  const fakeClient = new RpcClient({
    label: "Test",
    async sendRaw(payload: string): Promise<string> {
      const req = JSON.parse(payload) as {
        id: number;
        method: string;
        params: Record<string, unknown>;
      };
      calls.push({ method: req.method, params: req.params });
      return JSON.stringify({ jsonrpc: "2.0", id: req.id, result: { ok: true } });
    },
  });
  resetRpcForTests(fakeClient);
  try {
    appState.resetForTests();
    appState.initHostDefaults("mobile");
    appState.setBrowserPreferences({ open_links_in: "builtin" });
    appState.setRemoteStatus({
      connected: true,
      deviceId: "dev_vs_1",
      device: {
        device_id: "dev_vs_1",
        peer_key: "dev_vs_1_vscode",
        name: "VSCode Box",
        host: "vscode",
        online: true,
      },
    });

    // Built-in link on Mobile connected to VS Code routes to remote `shell.open_browser`.
    await openHostLink("https://example.com");
    assert.deepEqual(calls[0], {
      method: "shell.open_browser",
      params: { url: "https://example.com/" },
    });

    // Explicit `localOnly: true` (Settings/About) stays on Mobile via `local_only: true`.
    await openHostLink("https://docs.operon.dev", { localOnly: true });
    assert.deepEqual(calls[1], {
      method: "shell.open_external",
      params: { url: "https://docs.operon.dev/", local_only: true },
    });

    // Connected to Desktop unlocks Right Sidebar effectiveHostKind = desktop.
    appState.setRemoteStatus({
      connected: true,
      deviceId: "dev_desk_1",
      device: {
        device_id: "dev_desk_1",
        peer_key: "dev_desk_1_desktop",
        name: "PC",
        host: "desktop",
        online: true,
      },
    });
    appState.setActiveMode("work");
    const rsModel = buildRightSidebarDisplayModel(appState.getSnapshot(), [], 400);
    assert.equal(rsModel.effectiveHostKind, "desktop");
    assert.ok(rsModel.quickActions.some((a) => a.id === "browser"));
    assert.ok(rsModel.quickActions.some((a) => a.id === "files"));
    assert.ok(rsModel.quickActions.some((a) => a.id === "review"));
    assert.ok(rsModel.quickActions.some((a) => a.id === "terminal"));
  } finally {
    resetRpcForTests(null);
  }
});
