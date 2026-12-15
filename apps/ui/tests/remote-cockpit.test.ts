/**
 * Unit tests for the Mobile Remote Cockpit state, empty-state/input gating,
 * and `mockTransport.ts` remote/auth/sync flows.
 */

import assert from "node:assert/strict";
import test from "node:test";

import { shouldShowEmptyState } from "../src/ts/main-content/empty-state/state.js";
import { buildInputDisplayModel } from "../src/ts/main-content/input/state.js";
import {
  buildRemoteCockpitDisplayModel,
  isMobileRemoteDisconnected,
} from "../src/ts/remote/state.js";
import { createMockTransport } from "../src/ts/shared/mockTransport.js";
import { RpcClient } from "../src/ts/shared/rpc.js";
import { appState } from "../src/ts/shared/state.js";
import type {
  AuthStatusResult,
  RemoteConnectResult,
  RemoteDevicesResult,
  RemoteStatusResult,
  SyncNowResult,
} from "../src/ts/shared/types.js";

test("Mobile Remote Cockpit transitions cleanly between signed_out, device_picker, and connected", () => {
  appState.resetForTests();
  appState.initHostDefaults("mobile");

  // Hidden in Research mode on Mobile.
  assert.equal(buildRemoteCockpitDisplayModel(appState.getSnapshot()).viewKind, "hidden");
  assert.equal(isMobileRemoteDisconnected(appState.getSnapshot()), false);

  // Switch to Work -> signed_out when authAccount is null.
  assert.equal(appState.setActiveMode("work"), true);
  assert.equal(isMobileRemoteDisconnected(appState.getSnapshot()), true);
  assert.equal(buildRemoteCockpitDisplayModel(appState.getSnapshot()).viewKind, "signed_out");
  assert.equal(shouldShowEmptyState(appState.getSnapshot(), []), false);

  const inputDisconnected = buildInputDisplayModel(appState.getSnapshot(), [], {
    draftText: "Run tests",
    attachments: [],
    draftHasUserMessage: false,
    isVoiceListening: false,
    usedInputTokens: 0,
    contextWindowLimit: 128000,
    compactionThresholdRatio: 0.95,
    availableBranches: ["main"],
    providers: [],
  });
  assert.equal(inputDisconnected.canSubmit, false);

  // Sign in -> device_picker.
  appState.setAuthAccount({
    sub: "sub_1",
    email: "alex@operon.dev",
    name: "Alex Mercer",
    avatar_url: "",
  });
  appState.setRemoteDevices([
    {
      device_id: "dev_desktop_01",
      name: "Workstation",
      host: "desktop",
      workspace_dir: "D:\\Operon",
      online: true,
    },
  ]);
  const pickerModel = buildRemoteCockpitDisplayModel(appState.getSnapshot());
  assert.equal(pickerModel.viewKind, "device_picker");
  assert.equal(pickerModel.devices.length, 1);

  // Connect -> connected banner + empty-state quote restored.
  appState.setRemoteStatus({
    connected: true,
    deviceId: "dev_desktop_01",
    device: pickerModel.devices[0],
  });
  const connectedModel = buildRemoteCockpitDisplayModel(appState.getSnapshot());
  assert.equal(connectedModel.viewKind, "connected");
  assert.equal(connectedModel.showConnectedBanner, true);
  assert.equal(connectedModel.connectedDevice?.name, "Workstation");
  assert.equal(isMobileRemoteDisconnected(appState.getSnapshot()), false);
  assert.equal(shouldShowEmptyState(appState.getSnapshot(), []), true);
});

test("mockTransport supports auth.signin, remote.{devices,connect,status,disconnect}, and sync.now", async () => {
  const client = new RpcClient(createMockTransport("mobile"));

  const signedIn = await client.call<AuthStatusResult>("auth.signin", {});
  assert.equal(signedIn.signed_in, true);

  const synced = await client.call<SyncNowResult>("sync.now", {});
  assert.equal(synced.ok, true);
  assert.equal(typeof synced.uploaded, "number");

  const devices = await client.call<RemoteDevicesResult>("remote.devices", {});
  assert.equal(devices.devices.length, 2);
  assert.equal(devices.devices[0].device_id, "dev_desktop_01");
  assert.equal(devices.devices[0].online, true);
  assert.equal(devices.devices[1].host, "vscode");
  assert.equal(devices.devices[1].online, false);

  const connected = await client.call<RemoteConnectResult>("remote.connect", {
    device_id: "dev_desktop_01",
  });
  assert.equal(connected.connected, true);
  assert.equal(connected.device.name, "Workstation");

  const status = await client.call<RemoteStatusResult>("remote.status", {});
  assert.equal(status.connected, true);
  assert.equal(status.device_id, "dev_desktop_01");
  assert.equal(status.transport, "webrtc");
  assert.equal(status.p2p_configured, true);

  const disconnected = await client.call<RemoteStatusResult>("remote.disconnect", {});
  assert.equal(disconnected.connected, false);
  assert.equal(disconnected.device_id, null);
});
