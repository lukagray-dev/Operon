/**
 * Comprehensive unit + integration tests for Operon's cross-surface Settings Panel.
 */

import assert from "node:assert/strict";
import test from "node:test";
import {
  getSettingsBundleIpc,
  openSettingsHostTabIpc,
  saveAppConfigIpc,
  saveMcpConfigIpc,
  savePermissionsConfigIpc,
  saveProfileConfigIpc,
  signInGoogleIpc,
  syncNowIpc,
} from "../src/ts/settings/ipc.js";
import {
  buildGoogleSignInParams,
  formatRpcErrorMessage,
  isMissingGoogleClientIdError,
} from "../src/ts/shared/authError.js";
import { SETTINGS_CATEGORIES } from "../src/ts/settings/left-sidebar/categories.js";
import {
  browseMcpCatalogIpc,
  browseMcpMarketplaceIpc,
  importMcpArchiveIpc,
  installMcpNpmIpc,
  signInMcpIpc,
  testMcpConnectionIpc,
} from "../src/ts/settings/main-content/connectors/ipc.js";
import {
  catalogConnector,
  catalogPresentation,
  isImportableRemote,
  isStaticRegistryUrl,
  OFFICIAL_REGISTRY_URL,
  OHUB_REGISTRY_URL,
  registrySourceLabel,
} from "../src/ts/settings/main-content/connectors/browse.js";
import {
  connectorLink,
  connectorTitle,
} from "../src/ts/settings/main-content/connectors/overview.js";
import { isConnectorImage } from "../src/ts/settings/main-content/connectors/artwork.js";
import { loadMcpIconIpc } from "../src/ts/settings/main-content/connectors/ipc.js";
import { parseMarketplaceSource } from "../src/ts/settings/main-content/connectors/marketplace.js";
import {
  addAllowlistEntry,
  createDefaultMcpServer,
  formatCommandArgs,
  isRetiredMcpEndpoint,
  normalizeConnectorId,
  parseCommandArgs,
} from "../src/ts/settings/main-content/connectors/types.js";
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
import type { PermissionsConfig, StorageChangedNotification } from "../src/ts/shared/types.js";

test("detectViewKind and detectInitialSettingsTab parse query and dataset attributes", () => {
  assert.equal(detectViewKind({ search: "?host=chrome&view=settings" }), "settings");
  assert.equal(detectViewKind({ dataView: "settings" }), "settings");
  assert.equal(detectViewKind({ search: "?host=desktop" }), "workspace");

  assert.equal(detectInitialSettingsTab({ search: "?view=settings&tab=models" }), "models");
  assert.equal(detectInitialSettingsTab({ dataSettingsTab: "permissions" }), "permissions");
  assert.equal(detectInitialSettingsTab({ search: "?tab=connectors" }), "connectors");
  assert.equal(detectInitialSettingsTab({ search: "?tab=channels" }), "connectors");
  assert.equal(detectInitialSettingsTab({ dataSettingsTab: "connectors" }), "connectors");
  assert.equal(detectInitialSettingsTab({ search: "?tab=nonexistent" }), null);
});

test("appState.openSettings & resolveUiFontAttributes map bundled fonts and tabs", () => {
  appState.resetForTests();
  appState.openSettings("about");
  assert.equal(appState.getSettingsOpen(), true);
  assert.equal(appState.getActiveSettingsTab(), "about");
  appState.openSettings("connectors");
  assert.equal(appState.getActiveSettingsTab(), "connectors");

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
  assert.equal(SETTINGS_CATEGORIES.length, 9);
  assert.equal(SETTINGS_CATEGORIES[3].id, "permissions");
  assert.equal(SETTINGS_CATEGORIES[4].id, "browser");
  assert.deepEqual(getCategoryAvailability("browser", "desktop"), {
    desktopOnly: false,
    badgeLabel: null,
  });
  assert.deepEqual(getCategoryAvailability("browser", "vscode"), {
    desktopOnly: false,
    badgeLabel: null,
  });
  assert.deepEqual(getCategoryAvailability("browser", "chrome"), {
    desktopOnly: false,
    badgeLabel: null,
  });
  assert.deepEqual(getCategoryAvailability("browser", "mobile"), {
    desktopOnly: true,
    badgeLabel: "Runs on Work host",
  });
  assert.equal(detectInitialSettingsTab({ search: "?tab=schedule" }), "schedule");
  assert.equal(getCategoryAvailability("schedule", "mobile").badgeLabel, "Desktop only");
  assert.equal(getCategoryAvailability("schedule", "desktop").desktopOnly, false);
  const connectorsCat = SETTINGS_CATEGORIES.find((cat) => cat.id === "connectors");
  assert.equal(connectorsCat?.label, "Connectors");

  // Connector badges describe the Work host, independently of Schedule's desktop restriction.
  for (const host of ["desktop", "vscode", "chrome"] as const) {
    assert.deepEqual(getCategoryAvailability("connectors", host), {
      desktopOnly: false,
      badgeLabel: null,
    });
  }
  assert.deepEqual(getCategoryAvailability("connectors", "mobile"), {
    desktopOnly: true,
    badgeLabel: "Runs on Work host",
  });

  settingsState.resetForTests();
  settingsState.setActiveTab("appearance");
  settingsState.setMobileView("detail");
  assert.equal(settingsState.getActiveTab(), "appearance");
  assert.equal(settingsState.getMobileView(), "detail");
});

test("collectHighRiskPermissionWarnings detects Allow on sensitive built-in and MCP tools", () => {
  const safePerms: PermissionsConfig = {
    version: 1,
    tools_enabled: true,
    allowed_directories: ["~/.operon/workspace"],
    fs_tools: { mode: "custom", read_file: "allow", write_file: "ask", edit_file: "ask" },
    global_tools: { mode: "custom", web_search: "allow", run_command: "ask" },
    browser_tools: { mode: "custom", browser_tabs: "allow", browser_click: "ask" },
    mcp_tools: {
      servers: { mcp_github: { mode: "custom", search_issues: "allow", delete_repo: "deny" } },
    },
  };
  assert.equal(collectHighRiskPermissionWarnings(safePerms).length, 0);

  const riskyPerms: PermissionsConfig = {
    ...safePerms,
    global_tools: { mode: "allow_all" },
    mcp_tools: { servers: { mcp_github: { mode: "custom", delete_repo: "allow" } } },
  };
  const warnings = collectHighRiskPermissionWarnings(riskyPerms);
  assert.equal(warnings.length, 1);
  assert.match(warnings[0], /run_command/);
  assert.match(warnings[0], /delete_repo/);

  assert.equal(
    resolveEffectiveToolDecision({ mode: "ask_all", write_file: "allow" }, "write_file"),
    "ask",
  );
  assert.equal(groupModeToTriState("custom"), null);
  assert.equal(groupModeToTriState("deny_all"), "deny");

  assert.equal(FS_TOOL_DESCRIPTORS.find((t) => t.key === "read_file")?.label, "Read File");
  assert.equal(formatFriendlyToolName("search_issues"), "Search Issues");
  assert.equal(formatFriendlyToolName("create-event"), "Create Event");
});

test("marketplace sources preserve refs and deduplicate repository paths", () => {
  assert.deepEqual(
    parseMarketplaceSource(
      " owner/repo ",
      " main ",
      "plugins/tools\r\n\nplugins/tools\n.agents/plugins",
    ),
    {
      source: "owner/repo",
      ref: "main",
      sparse_paths: ["plugins/tools", ".agents/plugins"],
    },
  );
  assert.deepEqual(parseMarketplaceSource("D:\\My Catalog", "", ""), { source: "D:\\My Catalog" });
  assert.deepEqual(parseMarketplaceSource(OHUB_REGISTRY_URL, "ignored", "ignored"), {
    source: OHUB_REGISTRY_URL,
    kind: "registry",
  });
  assert.deepEqual(parseMarketplaceSource(OFFICIAL_REGISTRY_URL, "", ""), {
    source: OFFICIAL_REGISTRY_URL,
    kind: "registry",
  });
  assert.equal(isStaticRegistryUrl(OHUB_REGISTRY_URL), true);
  assert.equal(isStaticRegistryUrl(OFFICIAL_REGISTRY_URL), false);
  assert.equal(registrySourceLabel(OHUB_REGISTRY_URL), "O-Hub");
  assert.equal(registrySourceLabel(OFFICIAL_REGISTRY_URL), "Official MCP Registry");
  assert.equal(registrySourceLabel("https://mcp.acme.dev/v0.1/servers"), "mcp.acme.dev");
  assert.throws(() => parseMarketplaceSource(" ", "", ""), /source/);
  assert.throws(() => parseMarketplaceSource("owner/repo", "", "plugins/../outside"), /relative/);
});

test("MCP connector helpers and pure memory/allowlist validators behave deterministically", () => {
  assert.equal(normalizeConnectorId("  MCP Telegram  "), "mcp_telegram");
  assert.equal(normalizeConnectorId("!!!"), null);
  assert.deepEqual(parseCommandArgs(" -y   @modelcontextprotocol/server-github "), [
    "-y",
    "@modelcontextprotocol/server-github",
  ]);
  assert.equal(formatCommandArgs(["-y", "pkg"]), "-y pkg");
  assert.equal(createDefaultMcpServer("http").transport, "http");

  const initial = ["+919876543210"];
  assert.deepEqual(addAllowlistEntry(initial, " +919876543210 "), initial);
  assert.deepEqual(addAllowlistEntry(initial, " 12345 "), ["+919876543210", "12345"]);

  assert.equal(normalizeMemoryTopicFilename("rust-notes"), "rust-notes.md");
  assert.equal(normalizeMemoryTopicFilename("style.md"), "style.md");
  assert.equal(normalizeMemoryTopicFilename("../secrets.md"), null);
  assert.equal(normalizeMemoryTopicFilename("sub/dir.md"), null);
  assert.equal(normalizeMemoryTopicFilename("   "), null);
});

test("Settings IPC integrates end-to-end with mockTransport across config, connectors, models, and memory", async () => {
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
    assert.ok(bundle.mcp.servers.mcp_github);
    assert.ok(bundle.mcp.servers.mcp_telegram);

    // Save AppConfig & verify persistence
    bundle.app.ui.mono_font = "JetBrains Mono";
    bundle.app.behavior.global_auto_approve_default = true;
    bundle.app.behavior.compaction_threshold_ratio = 0.7;
    await saveAppConfigIpc(bundle.app);
    assert.equal((await getSettingsBundleIpc()).app.behavior.compaction_threshold_ratio, 0.7);

    // Save Profile & Provider Discovery
    bundle.profile_redacted.defaults.work_provider = "anthropic";
    bundle.profile_redacted.defaults.work_model = "claude-sonnet-5-5";
    await saveProfileConfigIpc(bundle.profile_redacted);
    const providersRes = await listProvidersIpc();
    assert.equal(providersRes.defaults.work_model, "claude-sonnet-5-5");

    const discovered = await discoverProviderModelsIpc("gemini", "", "AIzaTest1234");
    assert.ok(discovered.models.some((m) => m.id === "gemini-2.5-pro"));

    // Save Permissions
    bundle.permissions.tools_enabled = false;
    await savePermissionsConfigIpc(bundle.permissions);

    // Save Unified MCP Connectors (with optional inbound allowlist) & test probe
    bundle.mcp.servers.mcp_telegram.enabled = true;
    bundle.mcp.servers.mcp_telegram.inbound = {
      enabled: true,
      allowlist: ["99887766"],
      workspace_dir: "~/.operon/workspace",
    };
    bundle.mcp.marketplaces = [parseMarketplaceSource("owner/repo", "main", ".agents/plugins")];
    await saveMcpConfigIpc(bundle.mcp);
    assert.deepEqual((await getSettingsBundleIpc()).mcp.marketplaces, bundle.mcp.marketplaces);
    const marketplace = await browseMcpMarketplaceIpc(bundle.mcp.marketplaces[0]!);
    assert.equal(marketplace.servers[0]?.remotes[0]?.url, "https://reference.example.com/mcp");
    assert.equal(marketplace.servers[1]?.setup, "No bundled MCP configuration");
    const external = marketplace.servers[2]!;
    const resolved = await browseMcpMarketplaceIpc(bundle.mcp.marketplaces[0]!, {
      name: external.name,
      url: external.external_git!,
    });
    assert.equal(resolved.servers[0]?.remotes[0]?.url, "https://external.example.com/mcp");
    assert.equal(marketplace.next_cursor, null);
    await assert.rejects(
      () => browseMcpMarketplaceIpc({ source: "unsaved/repo" }),
      /Save this marketplace/,
    );
    const firstPage = await browseMcpCatalogIpc("");
    assert.equal(firstPage.servers[0]?.health, "healthy");
    assert.ok(firstPage.next_cursor);
    const officialPage = await browseMcpCatalogIpc("", undefined, OFFICIAL_REGISTRY_URL);
    assert.equal(officialPage.servers[0]?.health, undefined);
    assert.equal(
      catalogPresentation(officialPage.servers[0]!, "Official MCP Registry").source,
      "Official MCP Registry",
    );
    const secondPage = await browseMcpCatalogIpc("", firstPage.next_cursor);
    assert.equal(secondPage.servers[0]?.packages[0]?.identifier, "@example/files");
    const local = secondPage.servers[0]!;
    const installed = await installMcpNpmIpc(local.name, local.packages[0]!);
    assert.equal(installed.mcp.servers[installed.id]?.enabled, false);
    const imported = await importMcpArchiveIpc("fixture");
    assert.equal(imported.mcp.servers[imported.id]?.enabled, false);
    assert.ok(imported.mcp.servers[installed.id]);
    assert.deepEqual(imported.mcp.marketplaces, bundle.mcp.marketplaces);
    assert.equal(secondPage.next_cursor, null);
    const searchPage = await browseMcpCatalogIpc("documents");
    assert.equal(searchPage.servers.length, 1);
    const listing = searchPage.servers[0]!;
    const remote = listing.remotes[0]!;
    assert.equal(isImportableRemote(remote), true);
    assert.equal(
      isImportableRemote({ ...remote, url: "https://example.com/{account}/mcp" }),
      false,
    );
    for (const url of [
      "https://SERVER.SMITHERY.AI./@faithk7/gmail-mcp/mcp",
      "https://gmail.run.tools/mcp",
      "https://run.tools/mcp",
    ]) {
      assert.equal(isRetiredMcpEndpoint(url), true);
      assert.equal(isImportableRemote({ ...remote, url }), false);
    }
    for (const url of [
      "https://www.smithery.ai/mcp",
      "https://fake.run.tools.example/mcp?url=server.smithery.ai",
    ]) {
      assert.equal(isRetiredMcpEndpoint(url), false);
      assert.equal(isImportableRemote({ ...remote, url }), true);
    }
    const entry = catalogConnector(bundle.mcp, listing, remote);
    assert.equal(entry.config?.enabled, false);
    assert.deepEqual(entry.config?.headers, { Authorization: "" });
    assert.equal(entry.config?.presentation?.title, listing.title);
    assert.equal(entry.config?.presentation?.description, listing.description);
    assert.equal(entry.config?.presentation?.version, "1.2.0");
    assert.equal(entry.config?.presentation?.website, "https://documents.example.com/");
    assert.equal(entry.config?.presentation?.icon, "https://documents.example.com/icon.svg");
    assert.ok(isConnectorImage((await loadMcpIconIpc(listing.icon!)) ?? ""));
    const existing = { ...entry.config!, enabled: true, presentation: undefined };
    const refreshed = catalogConnector(
      { ...bundle.mcp, servers: { [entry.id]: existing } },
      listing,
      remote,
    );
    assert.equal(refreshed.id, entry.id);
    assert.equal(refreshed.config?.enabled, true);
    assert.deepEqual(refreshed.config?.headers, existing.headers);
    assert.equal(refreshed.config?.presentation?.title, listing.title);
    const withMissingIcon = { ...entry.config!, presentation: { title: "Saved Title" } };
    const withArtwork = catalogConnector(
      { ...bundle.mcp, servers: { [entry.id]: withMissingIcon } },
      listing,
      remote,
    );
    assert.equal(withArtwork.config?.presentation?.title, "Saved Title");
    assert.equal(withArtwork.config?.presentation?.icon, listing.icon);
    const authConfig = {
      ...bundle.mcp,
      servers: { ...bundle.mcp.servers, [entry.id]: entry.config! },
    };
    await saveMcpConfigIpc(authConfig);
    assert.equal((await testMcpConnectionIpc(entry.id)).requires_sign_in, true);
    assert.equal((await signInMcpIpc(entry.id)).ok, true);
    assert.equal((await testMcpConnectionIpc(entry.id)).ok, true);
    assert.deepEqual(
      catalogConnector(
        {
          ...bundle.mcp,
          servers: { ...bundle.mcp.servers, [entry.id]: entry.config! },
        },
        listing,
        remote,
      ),
      { id: entry.id },
    );
    const testRes = await testMcpConnectionIpc("mcp_telegram");
    assert.equal(testRes.ok, true);
    assert.ok(testRes.tools.length > 0);
    for (const tool of testRes.tools) {
      assert.ok(testRes.permissions?.mcp_tools.servers.mcp_telegram?.[tool]);
    }

    // Markdown memory CRUD & protected core file guard
    const memList = await listMemoryFilesIpc();
    assert.ok(memList.files.some((f) => f.filename === "SOUL.md" && f.protected));
    const soulContent = await readMemoryFileIpc("SOUL.md");
    assert.match(soulContent.content, /Operon Persona/);

    await assert.rejects(() => deleteMemoryFileIpc("SOUL.md"), /RPC -32001/);

    await writeMemoryFileIpc("notes.md", "# Notes\n\nVerified.\n");
    const notesContent = await readMemoryFileIpc("notes.md");
    assert.match(notesContent.content, /Verified/);
    await deleteMemoryFileIpc("notes.md");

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
    assert.equal(reloaded.permissions.tools_enabled, false);
    assert.equal(reloaded.mcp.servers.mcp_telegram.enabled, true);
    assert.deepEqual(reloaded.mcp.servers.mcp_telegram.inbound?.allowlist, ["99887766"]);

    await Promise.resolve();
    assert.ok(changedScopes.some((s) => s.includes("config")));
    assert.ok(changedScopes.some((s) => s.includes("memory")));
  } finally {
    unsub();
    resetRpcForTests(null);
  }
});

test("connector overviews use publisher titles and validate external links", () => {
  assert.equal(connectorTitle("registry.dns/calendar_tools"), "Calendar Tools");
  assert.equal(connectorTitle("mcp_telegram"), "Telegram");
  assert.equal(
    connectorTitle("calendar_tools", { title: " Calendar by Example " }),
    "Calendar by Example",
  );
  assert.equal(connectorLink("https://example.com/docs")?.hostname, "example.com");
  for (const url of [
    "file:///config.json",
    "javascript:alert(1)",
    "https://user:secret@example.com",
  ]) {
    assert.equal(connectorLink(url), null);
    assert.equal(isConnectorImage(url), false);
  }
  assert.equal(isConnectorImage("data:text/html;base64,PHNjcmlwdD4="), false);
});

test("Google OAuth error helpers and RPC sign-in formatting behave cleanly", async () => {
  const missingErr = new Error(
    "RPC -32602: validation error: Google Sign-In is not configured in this build (OPERON_GOOGLE_CLIENT_ID is unset).",
  );
  assert.equal(isMissingGoogleClientIdError(missingErr), false);
  assert.equal(
    isMissingGoogleClientIdError(new Error("Google OAuth Client ID is not configured")),
    true,
  );
  assert.equal(
    formatRpcErrorMessage(missingErr),
    "Google Sign-In is not configured in this build (OPERON_GOOGLE_CLIENT_ID is unset).",
  );
  assert.deepEqual(
    buildGoogleSignInParams({
      client_id: "  abc.apps.googleusercontent.com ",
      client_secret: "  ",
    }),
    { client_id: "abc.apps.googleusercontent.com" },
  );

  // Verify signInGoogleIpc calls auth.signin over JSON-RPC
  const calls: Array<{ method: string; params: Record<string, unknown> }> = [];
  const client = new RpcClient({
    label: "test-oauth-transport",
    sendRaw: async (payload: string) => {
      const parsed = JSON.parse(payload) as {
        id: number;
        method: string;
        params: Record<string, unknown>;
      };
      calls.push({ method: parsed.method, params: parsed.params });
      return JSON.stringify({
        jsonrpc: "2.0",
        id: parsed.id,
        result: { signed_in: true, account: null },
      });
    },
  });
  resetRpcForTests(client);
  try {
    await signInGoogleIpc();
    assert.deepEqual(calls[0], {
      method: "auth.signin",
      params: {},
    });
  } finally {
    resetRpcForTests(null);
  }
});
