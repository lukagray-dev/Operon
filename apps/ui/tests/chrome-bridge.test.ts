import assert from "node:assert/strict";
import { createHash } from "node:crypto";
import { readFile } from "node:fs/promises";
import test from "node:test";
import { runInNewContext } from "node:vm";

test("Chrome permits the shared empty nonce marker while requiring packaged styles", async () => {
  const manifest = JSON.parse(
    await readFile(new URL("../../../chrome/manifest.json", import.meta.url), "utf8"),
  );
  const html = await readFile(new URL("../../src/index.html", import.meta.url), "utf8");
  const style = html.match(/<style id="terminal-style-nonce">([^<]*)<\/style>/);
  assert.ok(style);
  assert.equal(style[1], "");
  const hash = createHash("sha256").update(style[1]).digest("base64");
  assert.ok(
    manifest.content_security_policy.extension_pages.includes(`style-src 'self' 'sha256-${hash}';`),
  );
});

test("Chrome routes concurrent panel and settings RPCs with matching page-local IDs", async () => {
  const source = await readFile(
    new URL("../../../chrome/src/background.js", import.meta.url),
    "utf8",
  );
  // Run the real worker with Chrome events and a controllable native host.
  type Frame = { jsonrpc: string; id: string | number; method?: string; result?: unknown };
  type Reply = { ok: boolean; payload?: string; error?: string };
  type PageListener = (
    message: { type: string; payload: string },
    sender: object,
    reply: (response: Reply) => void,
  ) => boolean;
  const sent: Frame[] = [];
  const notifications: unknown[] = [];
  let receivePageMessage!: PageListener;
  let receiveNativeFrame!: (message: Frame) => void;
  let disconnectNative!: () => void;
  const port = {
    onMessage: {
      addListener: (listener: typeof receiveNativeFrame) => {
        receiveNativeFrame = listener;
      },
    },
    onDisconnect: {
      addListener: (listener: typeof disconnectNative) => {
        disconnectNative = listener;
      },
    },
    postMessage: (frame: Frame) => sent.push(frame),
  };
  runInNewContext(source, {
    console,
    chrome: {
      sidePanel: { setPanelBehavior: async () => {} },
      runtime: {
        onMessage: {
          addListener: (listener: PageListener) => {
            receivePageMessage = listener;
          },
        },
        connectNative: () => port,
        sendMessage: async (message: unknown) => {
          notifications.push(message);
        },
      },
    },
  });
  const call = (method: string): Promise<Reply> =>
    new Promise((resolve) => {
      const payload = JSON.stringify({ jsonrpc: "2.0", id: 8, method, params: {} });
      assert.equal(receivePageMessage({ type: "operon.rpc", payload }, {}, resolve), true);
    });

  const cancel = call("session.cancel");
  const settings = call("settings.get");
  assert.notEqual(sent[0].id, sent[1].id);
  receiveNativeFrame({ jsonrpc: "2.0", id: sent[1].id, result: { app: {} } });
  receiveNativeFrame({ jsonrpc: "2.0", id: sent[0].id, result: { ok: true } });
  assert.deepEqual(JSON.parse((await cancel).payload!), {
    jsonrpc: "2.0",
    id: 8,
    result: { ok: true },
  });
  assert.deepEqual(JSON.parse((await settings).payload!), {
    jsonrpc: "2.0",
    id: 8,
    result: { app: {} },
  });

  const malformed = call("session.cancel");
  receiveNativeFrame({ jsonrpc: "2.0", id: sent[2].id });
  assert.match((await malformed).error ?? "", /Invalid JSON-RPC response/);

  const interrupted = call("session.cancel");
  disconnectNative();
  assert.match((await interrupted).error ?? "", /disconnected/);
  const retried = call("session.cancel");
  receiveNativeFrame({ jsonrpc: "2.0", id: sent[4].id, result: { ok: true } });
  assert.equal((await retried).ok, true);
  assert.equal(notifications.length, 0);
});
