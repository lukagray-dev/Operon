import assert from "node:assert/strict";
import test from "node:test";

import { messagesState } from "../src/ts/main-content/messages/shared/state.js";
import { notifyPermissionRequest, notifyResponseComplete } from "../src/ts/shared/notifications.js";
import { appState } from "../src/ts/shared/state.js";
import { syncTitlebarUpdateButton } from "../src/ts/titlebar/updater-ui.js";

test("appState stores and exposes all seven Session & Chat Defaults", () => {
  appState.setBehaviorPreferences({
    globalAutoApproveDefault: true,
    autoScrollStream: false,
    autoCollapseReasoningTools: true,
    notifyOnPermissionRequest: false,
    notifyOnResponseComplete: false,
    autoUpdateChecks: false,
    compactionThresholdRatio: 0.75,
  });

  assert.deepEqual(appState.getBehaviorPreferences(), {
    globalAutoApproveDefault: true,
    autoScrollStream: false,
    autoCollapseReasoningTools: true,
    notifyOnPermissionRequest: false,
    notifyOnResponseComplete: false,
    autoUpdateChecks: false,
    compactionThresholdRatio: 0.75,
  });

  appState.setBehaviorPreferences({
    globalAutoApproveDefault: false,
    autoScrollStream: true,
    autoCollapseReasoningTools: false,
    notifyOnPermissionRequest: true,
    notifyOnResponseComplete: true,
    autoUpdateChecks: true,
    compactionThresholdRatio: 0.95,
  });
});

test("finishStreamingTurn collapses expanded work_groups only when autoCollapseReasoningTools is enabled", () => {
  messagesState.clear();
  appState.setBehaviorPreferences({ autoCollapseReasoningTools: false });

  messagesState.startOptimisticTurn("ses_test", "hello");
  messagesState.applySessionEvent("ses_test", {
    type: "ToolCallStart",
    call_id: "call_1",
    name: "read_files",
  });
  const turn = messagesState.getAssistantTurnById(messagesState.getStreamingTurnId()!);
  assert.ok(turn);
  const wgIdx = turn.blocks.findIndex((b) => b.kind === "work_group");
  assert.ok(wgIdx >= 0);
  const wgBlock = turn.blocks[wgIdx];
  assert.equal(wgBlock.kind, "work_group");
  wgBlock.data.is_expanded = true;
  wgBlock.data.items[0].is_expanded = true;

  messagesState.finishStreamingTurn();
  assert.equal(wgBlock.data.is_expanded, true);
  assert.equal(wgBlock.data.items[0].is_expanded, true);

  messagesState.clear();
  appState.setBehaviorPreferences({ autoCollapseReasoningTools: true });
  messagesState.startOptimisticTurn("ses_test", "hello again");
  messagesState.applySessionEvent("ses_test", {
    type: "ToolCallStart",
    call_id: "call_2",
    name: "read_files",
  });
  const turn2 = messagesState.getAssistantTurnById(messagesState.getStreamingTurnId()!);
  assert.ok(turn2);
  const wgBlock2 = turn2.blocks.find((b) => b.kind === "work_group");
  assert.ok(wgBlock2 && wgBlock2.kind === "work_group");
  wgBlock2.data.is_expanded = true;
  wgBlock2.data.items[0].is_expanded = true;

  messagesState.finishStreamingTurn();
  assert.equal(wgBlock2.data.is_expanded, false);
  assert.equal(wgBlock2.data.items[0].is_expanded, false);
  messagesState.clear();
});

test("notification helpers respect behavior toggles without throwing in Node", () => {
  appState.setBehaviorPreferences({
    notifyOnPermissionRequest: false,
    notifyOnResponseComplete: false,
  });
  assert.doesNotThrow(() => notifyPermissionRequest("run_command", "npm test"));
  assert.doesNotThrow(() => notifyResponseComplete("Test Session"));
});

test("syncTitlebarUpdateButton hides button unless updater status is ready", () => {
  const classes = new Set<string>();
  const attrs = new Map<string, string>();
  const fakeButton = {
    classList: {
      toggle: (cls: string, force?: boolean) => {
        if (force) classes.add(cls);
        else classes.delete(cls);
      },
    },
    setAttribute: (k: string, v: string) => attrs.set(k, v),
  } as unknown as HTMLButtonElement;

  syncTitlebarUpdateButton(fakeButton, null);
  assert.equal(classes.has("hidden"), true);

  syncTitlebarUpdateButton(fakeButton, {
    status: "up-to-date",
    currentVersion: "0.1.0",
    availableVersion: null,
    releaseUrl: null,
    sha256Verified: false,
    errorMessage: null,
    arch: "x86_64",
    installKind: "portable",
  });
  assert.equal(classes.has("hidden"), true);

  syncTitlebarUpdateButton(fakeButton, {
    status: "ready",
    currentVersion: "0.1.0",
    availableVersion: "0.2.0",
    releaseUrl: "https://github.com/lukagray-dev/Operon/releases/tag/v0.2.0",
    sha256Verified: true,
    errorMessage: null,
    arch: "x86_64",
    installKind: "portable",
  });
  assert.equal(classes.has("hidden"), false);
  assert.equal(attrs.get("title"), "Restart to update to v0.2.0");
});
