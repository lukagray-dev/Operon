/**
 * Comprehensive unit + integration tests for Operon's cross-surface Settings Panel.
 */

import assert from "node:assert/strict";
import test from "node:test";
import {
  getSettingsBundleIpc,
  openSettingsHostTabIpc,
  saveAppConfigIpc,
  saveChannelsConfigIpc,
  savePermissionsConfigIpc,
  saveProfileConfigIpc,
  syncNowIpc,
} from "../src/ts/settings/ipc.js";
import { SETTINGS_CATEGORIES } from "../src/ts/settings/left-sidebar/categories.js";
import {
  requestWhatsAppPairingIpc,
  testChannelConnectionIpc,
} from "../src/ts/settings/main-content/channels/ipc.js";
import { addOwnerAllowlistEntry } from "../src/ts/settings/main-content/channels/sharedForm.js";
import { CHANNEL_DESCRIPTORS } from "../src/ts/settings/main-content/channels/types.js";
import {
  deleteMemoryFileIpc,
  listMemoryFilesIpc,
  readMemoryFileIpc,
  writeMemoryFileIpc,
} from "../src/ts/settings/main-content/memory/ipc.js";
import { normalizeMemoryTopicFilename } from "../src/ts/settings/main-content/memory/types.js";
import {
  discoverProviderModelsIpc,
  listProvidersIpc,
} from "../src/ts/settings/main-content/models/ipc.js";
import { collectHighRiskPermissionWarnings } from "../src/ts/settings/main-content/permissions/permissions.js";
import {
  formatFriendlyToolName,
  FS_TOOL_DESCRIPTORS,
  groupModeToTriState,
  resolveEffectiveToolDecision,
} from "../src/ts/settings/main-content/permissions/types.js";
import { getCategoryAvailability, settingsState } from "../src/ts/settings/state.js";
import { detectInitialSettingsTab, detectViewKind } from "../src/ts/shared/host.js";
import { createMockTransport } from "../src/ts/shared/mockTransport.js";
import { resetRpcForTests, RpcClient } from "../src/ts/shared/rpc.js";
import { appState, resolveUiFontAttributes } from "../src/ts/shared/state.js";
import type { RolePermissionsProfile, StorageChangedNotification } from "../src/ts/shared/types.js";

test("detectViewKind and detectInitialSettingsTab parse query and dataset attributes", () => {
  assert.equal(detectViewKind({ search: "?host=chrome&view=settings" }), "settings");
  assert.equal(detectViewKind({ dataView: "settings" }), "settings");
  assert.equal(detectViewKind({ search: "?host=desktop" }), "workspace");

  assert.equal(detectInitialSettingsTab({ search: "?view=settings&tab=models" }), "models");
  assert.equal(detectInitialSettingsTab({ dataSettingsTab: "permissions" }), "permissions");
  assert.equal(detectInitialSettingsTab({ search: "?tab=connectors" }), "channels");
  assert.equal(detectInitialSettingsTab({ dataSettingsTab: "connectors" }), "channels");
  assert.equal(detectInitialSettingsTab({ search: "?tab=nonexistent" }), null);
});

test("appState.openSettings & resolveUiFontAttributes map bundled fonts and tabs", () => {
  appState.resetForTests();
  appState.openSettings("about");
  assert.equal(appState.getSettingsOpen(), true);
  assert.equal(appState.getActiveSettingsTab(), "about");
  appState.openSettings("channels");
  assert.equal(appState.getActiveSettingsTab(), "channels");

  assert.deepEqual(
    resolveUiFontAttributes({
      mono_font: "JetBrains Mono",
      assistant_font: "Merriweather",
      ui_font: "Inter",
    }),
    {
      monoFont: "jetbrains-mono",
      assistantFont: "merriweather",
      uiFont: "inter",
    },
  );
});

test("Settings categories and Desktop-only capability badges", () => {
  assert.equal(SETTINGS_CATEGORIES.length, 7);
  const connectorsCat = SETTINGS_CATEGORIES.find((cat) => cat.id === "channels");
  assert.equal(connectorsCat?.label, "Connectors");

  assert.equal(getCategoryAvailability("channels", "desktop").desktopOnly, false);
  assert.equal(getCategoryAvailability("channels", "mobile").badgeLabel, "Desktop only");
  assert.equal(getCategoryAvailability("channels", "vscode").badgeLabel, "Desktop only");
  assert.equal(getCategoryAvailability("channels", "chrome").badgeLabel, "Desktop only");

  settingsState.resetForTests();
  settingsState.setActiveTab("appearance");
  settingsState.setMobileView("detail");
  assert.equal(settingsState.getActiveTab(), "appearance");
  assert.equal(settingsState.getMobileView(), "detail");
});

test("collectHighRiskPermissionWarnings detects Guest exposure and Allow on sensitive tools", () => {
  const safeOwner: RolePermissionsProfile = {
    tools_enabled: true,
    allowed_directories: ["~/.operon/workspace"],
    fs_tools: { mode: "custom", read_files: "allow", write_file: "ask", edit_file: "ask" },
    global_tools: { mode: "custom", web_search: "allow", run_command: "ask" },
    browser_tools: { mode: "custom", browser_tabs: "allow", browser_click: "ask" },
    mcp_tools: {
      servers: { mcp_github: { mode: "custom", search_issues: "allow", delete_repo: "deny" } },
    },
  };
  assert.equal(collectHighRiskPermissionWarnings(safeOwner, "owner").length, 0);

  const riskyOwner: RolePermissionsProfile = {
    ...safeOwner,
    global_tools: { mode: "allow_all" },
    mcp_tools: { servers: { mcp_github: { mode: "custom", delete_repo: "allow" } } },
  };
  const ownerWarnings = collectHighRiskPermissionWarnings(riskyOwner, "owner");
  assert.equal(ownerWarnings.length, 1);
  assert.match(ownerWarnings[0], /run_command/);
  assert.match(ownerWarnings[0], /delete_repo/);

  const enabledGuest: RolePermissionsProfile = {
    ...safeOwner,
    tools_enabled: true,
  };
  const guestWarnings = collectHighRiskPermissionWarnings(enabledGuest, "guest");
  assert.equal(guestWarnings.length, 1);
  assert.match(guestWarnings[0], /External Guest tool execution is ENABLED/);

  assert.equal(
    resolveEffectiveToolDecision({ mode: "ask_all", write_file: "allow" }, "write_file"),
    "ask",
  );
  assert.equal(groupModeToTriState("custom"), null);
  assert.equal(groupModeToTriState("deny_all"), "deny");

  assert.equal(FS_TOOL_DESCRIPTORS.find((t) => t.key === "read_files")?.label, "Read Files");
  assert.equal(formatFriendlyToolName("search_issues"), "Search Issues");
  assert.equal(formatFriendlyToolName("create-event"), "Create Event");
});

test("Channel descriptors and pure memory/allowlist validators behave deterministically", () => {
  assert.deepEqual(
    CHANNEL_DESCRIPTORS.map((c) => c.id),
    ["whatsapp", "telegram", "discord", "slack", "feishu"],
  );

  const initial = ["+919876543210"];
  assert.deepEqual(addOwnerAllowlistEntry(initial, " +919876543210 "), initial);
  assert.deepEqual(addOwnerAllowlistEntry(initial, " 12345 "), ["+919876543210", "12345"]);

  assert.equal(normalizeMemoryTopicFilename("rust-notes"), "rust-notes.md");
  assert.equal(normalizeMemoryTopicFilename("style.md"), "style.md");
  assert.equal(normalizeMemoryTopicFilename("../secrets.md"), null);
  assert.equal(normalizeMemoryTopicFilename("sub/dir.md"), null);
  assert.equal(normalizeMemoryTopicFilename("   "), null);
});

test("Settings IPC integrates end-to-end with mockTransport across config, channels, models, and memory", async () => {
  const client = new RpcClient(createMockTransport("desktop"));
  resetRpcForTests(client);

  const changedScopes: string[][] = [];
  const unsub = client.onNotification<StorageChangedNotification>("storage.changed", (n) => {
    changedScopes.push(n.scopes);
  });

  try {
    const bundle = await getSettingsBundleIpc();
    assert.equal(bundle.app.version, 1);
    assert.equal(bundle.app.ui.mono_font, "KodeMono");
    assert.equal(bundle.channels.whatsapp.id, "whatsapp");
    assert.equal(bundle.channels.telegram.id, "telegram");
    assert.equal(bundle.channels.discord.id, "discord");
    assert.equal(bundle.channels.slack.id, "slack");
    assert.equal(bundle.channels.feishu.id, "feishu");

    // Save AppConfig & verify persistence
    bundle.app.ui.mono_font = "JetBrains Mono";
    bundle.app.behavior.global_auto_approve_default = true;
    await saveAppConfigIpc(bundle.app);

    // Save Profile & Provider Discovery
    bundle.profile_redacted.defaults.work_provider = "anthropic";
    bundle.profile_redacted.defaults.work_model = "claude-sonnet-5-5";
    await saveProfileConfigIpc(bundle.profile_redacted);
    const providersRes = await listProvidersIpc();
    assert.equal(providersRes.defaults.work_model, "claude-sonnet-5-5");

    const discovered = await discoverProviderModelsIpc("gemini", "", "AIzaTest1234");
    assert.ok(discovered.models.some((m) => m.id === "gemini-2.5-pro"));

    // Save Permissions
    bundle.permissions.profiles.owner.tools_enabled = false;
    await savePermissionsConfigIpc(bundle.permissions);

    // Save Channels (all 5 treated uniformly) & test/pair helpers
    bundle.channels.discord.enabled = true;
    bundle.channels.discord.owner_allowlist = ["99887766"];
    await saveChannelsConfigIpc(bundle.channels);
    const testRes = await testChannelConnectionIpc("discord");
    assert.equal(testRes.ok, true);
    const pairCode = await requestWhatsAppPairingIpc("code");
    assert.equal(pairCode.pairing_code, "OPRN-8429");

    // Role-isolated Markdown memory CRUD & protected core file guard
    const ownerList = await listMemoryFilesIpc("owner");
    assert.ok(ownerList.files.some((f) => f.filename === "SOUL.md" && f.protected));
    const soulContent = await readMemoryFileIpc("owner", "SOUL.md");
    assert.match(soulContent.content, /Operon Owner Persona/);

    await assert.rejects(() => deleteMemoryFileIpc("owner", "SOUL.md"), /RPC -32001/);

    await writeMemoryFileIpc("owner", "notes.md", "# Notes\n\nVerified.\n");
    const notesContent = await readMemoryFileIpc("owner", "notes.md");
    assert.match(notesContent.content, /Verified/);
    await deleteMemoryFileIpc("owner", "notes.md");

    // Sync & host tab fallback
    const syncRes = await syncNowIpc();
    assert.equal(syncRes.ok, true);
    const tabRes = await openSettingsHostTabIpc("models");
    assert.equal(tabRes.opened_in_tab, false);
    const dirRes = await client.call<{ supported: boolean; path: string | null }>(
      "shell.pick_directory",
      { default_path: "D:\\Operon" },
    );
    assert.equal(dirRes.supported, false);

    // Reload bundle and verify mutations stuck
    const reloaded = await getSettingsBundleIpc();
    assert.equal(reloaded.app.ui.mono_font, "JetBrains Mono");
    assert.equal(reloaded.permissions.profiles.owner.tools_enabled, false);
    assert.equal(reloaded.channels.discord.enabled, true);

    await Promise.resolve();
    assert.ok(changedScopes.some((s) => s.includes("config")));
    assert.ok(changedScopes.some((s) => s.includes("memory")));
  } finally {
    unsub();
    resetRpcForTests(null);
  }
});
