/**
 * Unit + integration tests for the VS Code extension host helpers.
 */

import assert from "node:assert/strict";
import { existsSync } from "node:fs";
import { resolve } from "node:path";
import test from "node:test";
import { DaemonClient, resolveDaemonBinary } from "../src/daemonClient.js";
import { renderWebviewHtml } from "../src/webviewHtml.js";

test("renderWebviewHtml rewrites relative assets and injects strict CSP", () => {
  const sampleHtml = [
    "<!DOCTYPE html><html><head>",
    '<link rel="stylesheet" href="./css/shared/tokens.css" />',
    '</head><body><img src="./assets/logo.svg" />',
    '<script type="module" src="./js/app.js"></script></body></html>',
  ].join("");

  const rendered = renderWebviewHtml(
    sampleHtml,
    "https://webview.vscode-cdn.net",
    (rel) => `https://webview.vscode-cdn.net/ui/${rel}`,
  );

  assert.match(rendered, /Content-Security-Policy/);
  assert.match(rendered, /font-src https:\/\/webview\.vscode-cdn\.net/);
  assert.match(rendered, /href="https:\/\/webview\.vscode-cdn\.net\/ui\/css\/shared\/tokens\.css"/);
  assert.match(rendered, /src="https:\/\/webview\.vscode-cdn\.net\/ui\/assets\/logo\.svg"/);
  assert.match(rendered, /src="https:\/\/webview\.vscode-cdn\.net\/ui\/js\/app\.js"/);
});

test("renderWebviewHtml injects vscode host, escaped workspaceDir, and standalone settings view attributes", () => {
  const sampleHtml = '<html lang="en" data-host="desktop"><head></head><body></body></html>';
  const rendered = renderWebviewHtml(
    sampleHtml,
    "https://webview.vscode-cdn.net",
    (rel) => `https://webview.vscode-cdn.net/ui/${rel}`,
    { view: "settings", initialTab: "models", workspaceDir: 'D:\\Projects\\my-"app"' },
  );

  assert.match(
    rendered,
    /data-host="vscode" data-view="settings" data-settings-tab="models" data-workspace-dir="D:\\Projects\\my-&quot;app&quot;" data-asset-base="https:\/\/webview\.vscode-cdn\.net\/ui\/assets"/,
  );

  const noWorkspace = renderWebviewHtml(
    sampleHtml,
    "https://webview.vscode-cdn.net",
    (rel) => `https://webview.vscode-cdn.net/ui/${rel}`,
    { workspaceDir: null },
  );
  assert.equal(noWorkspace.includes("data-workspace-dir="), false);
});

test("DaemonClient completes live JSON-RPC 2.0 roundtrip against operon binary", async (t) => {
  const extRoot = resolve(__dirname, "..", "..");
  const binPath = resolveDaemonBinary(extRoot);
  if (!existsSync(binPath)) {
    t.skip(`Compiled operon binary not present at ${binPath}`);
    return;
  }

  const client = new DaemonClient(binPath);
  try {
    const rawReply = await client.sendRaw(
      JSON.stringify({
        jsonrpc: "2.0",
        id: 1,
        method: "test.ping",
        params: {},
      }),
    );

    const parsed = JSON.parse(rawReply) as {
      jsonrpc: string;
      id: number;
      error?: { code: number };
    };
    assert.equal(parsed.jsonrpc, "2.0");
    assert.equal(parsed.id, 1);
    assert.equal(parsed.error?.code, -32601);

    // Verify concurrent ID-correlated requests resolve cleanly out-of-order / in parallel.
    const [pingRaw, infoRaw] = await Promise.all([
      client.sendRaw(
        JSON.stringify({ jsonrpc: "2.0", id: 101, method: "system.ping", params: {} }),
      ),
      client.sendRaw(
        JSON.stringify({ jsonrpc: "2.0", id: 102, method: "system.info", params: {} }),
      ),
    ]);
    const ping = JSON.parse(pingRaw) as { id: number; result?: { ok?: boolean } };
    const info = JSON.parse(infoRaw) as { id: number; result?: { version?: string } };
    assert.equal(ping.id, 101);
    assert.equal(ping.result?.ok, true);
    assert.equal(info.id, 102);
    assert.equal(typeof info.result?.version, "string");
  } finally {
    client.dispose();
  }
});

test("DaemonClient dispatches host.rpc reverse requests back to daemon stdin", () => {
  const client = new DaemonClient("operon");
  const written: string[] = [];
  let captured: { method: string; params: Record<string, unknown> } | null = null;
  client.onReverseRequest(async (method, params) => {
    captured = { method, params };
    return { result: { ok: true } };
  });

  // Exercise the internal line handler with a synthetic child stdin writer.
  const anyClient = client as unknown as {
    child: { killed: boolean; stdin: { write: (s: string) => void } };
    handleStdoutLine: (line: string) => void;
  };
  anyClient.child = {
    killed: false,
    stdin: {
      write: (chunk: string) => written.push(chunk),
    },
  };

  anyClient.handleStdoutLine(
    JSON.stringify({
      jsonrpc: "2.0",
      id: "rev_test_1",
      method: "host.rpc",
      params: { method: "shell.open_browser", params: { url: "https://example.com" } },
    }),
  );

  return new Promise<void>((resolvePromise) => {
    setImmediate(() => {
      assert.deepEqual(captured, {
        method: "shell.open_browser",
        params: { url: "https://example.com" },
      });
      assert.equal(written.length, 1);
      const reply = JSON.parse(written[0]) as {
        jsonrpc: string;
        id: string;
        result?: { ok?: boolean };
      };
      assert.equal(reply.jsonrpc, "2.0");
      assert.equal(reply.id, "rev_test_1");
      assert.equal(reply.result?.ok, true);
      resolvePromise();
    });
  });
});
