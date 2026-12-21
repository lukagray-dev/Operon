/**
 * Unit tests for shared UI host detection and JSON-RPC 2.0 client correlation.
 */

import assert from "node:assert/strict";
import test from "node:test";
import { detectHost, detectHostWorkspaceDir, resolveAssetUrl } from "../src/ts/shared/host.js";
import { resolveMobileBackAction } from "../src/ts/shared/mobileNav.js";
import { getRpc, initRpc, RpcClient, type RawRpcTransport } from "../src/ts/shared/rpc.js";
import { appState } from "../src/ts/shared/state.js";

test("detectHost identifies all four Operon surfaces accurately", () => {
  assert.equal(detectHost({ hasVsCodeApi: true }), "vscode");
  assert.equal(detectHost({ hasChromeRuntime: true }), "chrome");
  assert.equal(
    detectHost({
      hasTauri: true,
      userAgent: "Mozilla/5.0 (Linux; Android 14)",
    }),
    "mobile",
  );
  assert.equal(
    detectHost({
      hasTauri: true,
      userAgent: "Mozilla/5.0 (Windows NT 10.0; Win64; x64)",
    }),
    "desktop",
  );
  assert.equal(detectHost({ search: "?host=chrome" }), "chrome");
});

test("RpcClient serializes JSON-RPC 2.0 requests and unwraps results", async () => {
  const captured: string[] = [];
  const mockTransport: RawRpcTransport = {
    label: "mock",
    async sendRaw(payload: string): Promise<string> {
      captured.push(payload);
      const parsed = JSON.parse(payload) as { id: number; method: string };
      return JSON.stringify({
        jsonrpc: "2.0",
        id: parsed.id,
        result: { pong: true, method: parsed.method },
      });
    },
  };

  const client = new RpcClient(mockTransport);
  const res = await client.call<{ pong: boolean; method: string }>("system.ping");
  assert.equal(res.pong, true);
  assert.equal(res.method, "system.ping");
  assert.equal(captured.length, 1);
  assert.equal(JSON.parse(captured[0]).jsonrpc, "2.0");
});

test("RpcClient rejects cleanly on JSON-RPC error payloads", async () => {
  const mockTransport: RawRpcTransport = {
    label: "mock-error",
    async sendRaw(payload: string): Promise<string> {
      const parsed = JSON.parse(payload) as { id: number };
      return JSON.stringify({
        jsonrpc: "2.0",
        id: parsed.id,
        error: { code: -32601, message: "method not found" },
      });
    },
  };

  const client = new RpcClient(mockTransport);
  await assert.rejects(() => client.call("unknown.method"), /RPC -32601: method not found/);
});

test("initRpc and getRpc return the same singleton client instance", () => {
  assert.throws(() => getRpc(), /not been initialized/);
  const first = initRpc("desktop");
  const second = initRpc("desktop");
  assert.equal(first, second);
  assert.equal(getRpc(), first);
});

test("resolveAssetUrl rewrites ./assets paths when data-asset-base is present", () => {
  assert.equal(resolveAssetUrl("./assets/logo.svg"), "./assets/logo.svg");

  const g = globalThis as unknown as { document?: Record<string, unknown> };
  const prevDoc = g.document;
  g.document = {
    documentElement: {
      dataset: {
        assetBase: "https://file+.vscode-resource.vscode-cdn.net/d%3A/Operon/apps/ui/dist/assets/",
      },
    },
  };
  try {
    assert.equal(
      resolveAssetUrl("./assets/icons/dev-tools/language/kotlin.svg"),
      "https://file+.vscode-resource.vscode-cdn.net/d%3A/Operon/apps/ui/dist/assets/icons/dev-tools/language/kotlin.svg",
    );
  } finally {
    if (prevDoc === undefined) {
      delete g.document;
    } else {
      g.document = prevDoc;
    }
  }
});

test("resolveMobileBackAction prioritizes dialogs, popovers, settings, panels, and drawer before exit", () => {
  appState.resetForTests();
  appState.initHostDefaults("mobile");

  assert.equal(
    resolveMobileBackAction({
      hasDialog: true,
      hasPopover: true,
      snapshot: appState.getSnapshot(),
    }),
    "dialog",
  );

  assert.equal(
    resolveMobileBackAction({
      hasDialog: false,
      hasPopover: true,
      snapshot: appState.getSnapshot(),
    }),
    "popover",
  );

  appState.setSettingsOpen(true);
  appState.setSidebarOpen(true);
  assert.equal(
    resolveMobileBackAction({
      hasDialog: false,
      hasPopover: false,
      snapshot: appState.getSnapshot(),
    }),
    "settings",
  );

  appState.setSettingsOpen(false);
  assert.equal(
    resolveMobileBackAction({
      hasDialog: false,
      hasPopover: false,
      snapshot: appState.getSnapshot(),
    }),
    "left_sidebar",
  );

  appState.setSidebarOpen(false);
  assert.equal(
    resolveMobileBackAction({
      hasDialog: false,
      hasPopover: false,
      snapshot: appState.getSnapshot(),
    }),
    "exit",
  );

  appState.resetForTests();
});

test("detectHostWorkspaceDir and initHostDefaults bind VS Code open folder only on vscode host", () => {
  assert.equal(detectHostWorkspaceDir({ dataWorkspaceDir: "D:\\Operon" }), "D:\\Operon");
  assert.equal(
    detectHostWorkspaceDir({ search: "?host=vscode&workspace_dir=D%3A%5CRepo" }),
    "D:\\Repo",
  );
  assert.equal(detectHostWorkspaceDir({ dataWorkspaceDir: "   " }), null);

  appState.resetForTests();
  appState.initHostDefaults("vscode", "workspace", null, "D:\\Operon");
  assert.equal(appState.getHostWorkspaceDir(), "D:\\Operon");
  assert.equal(appState.getActiveWorkspaceDir(), "D:\\Operon");

  // Switching folder updates activeWorkspaceDir while no session is open yet.
  appState.setHostWorkspaceDir("D:\\SecondRepo");
  assert.equal(appState.getActiveWorkspaceDir(), "D:\\SecondRepo");

  // Once a standalone session is active, host folder change preserves the open session's workspace.
  appState.selectSession("wrk_standalone", null);
  appState.setHostWorkspaceDir("D:\\ThirdRepo");
  assert.equal(appState.getHostWorkspaceDir(), "D:\\ThirdRepo");
  assert.equal(appState.getActiveWorkspaceDir(), null);

  // Desktop ignores hostWorkspaceDir so top-level drafts remain non-project.
  appState.resetForTests();
  appState.initHostDefaults("desktop", "workspace", null, "D:\\Operon");
  assert.equal(appState.getHostWorkspaceDir(), null);
  assert.equal(appState.getActiveWorkspaceDir(), null);
  appState.resetForTests();
});
