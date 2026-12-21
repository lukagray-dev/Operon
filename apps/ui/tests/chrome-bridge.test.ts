import assert from "node:assert/strict";
import { createHash } from "node:crypto";
import { readFile } from "node:fs/promises";
import test from "node:test";
import { runInNewContext } from "node:vm";
import { createHostTransport, RpcClient } from "../src/ts/shared/rpc.js";

test("Chrome gives an actionable error when the running worker does not support the RPC channel", async (t) => {
  const sendMessage = t.mock.fn(async (_message: unknown) => {
    throw new Error("Could not establish connection. Receiving end does not exist.");
  });
  const previousChrome = Object.getOwnPropertyDescriptor(globalThis, "chrome");
  Object.defineProperty(globalThis, "chrome", {
    configurable: true,
    value: { runtime: { sendMessage } },
  });
  t.after(() => {
    if (previousChrome) Object.defineProperty(globalThis, "chrome", previousChrome);
    else Reflect.deleteProperty(globalThis, "chrome");
  });

  const client = new RpcClient(createHostTransport("chrome"));
  await assert.rejects(client.call("session.cancel"), /Reload Operon in Extensions/);
  const message = sendMessage.mock.calls[0].arguments[0] as { type: string };
  assert.equal(message.type, "operon.rpc.v2");
});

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

test("Chrome opens Settings in a tab, reuses it, and reports tab API failures", async () => {
  const source = await readFile(new URL("../../../chrome/src/background.js", import.meta.url), "utf8");
  const extensionUrl = "chrome-extension://operon/";
  const base = `${extensionUrl}ui/index.html`;
  const manifest = JSON.parse(
    await readFile(new URL("../../../chrome/manifest.json", import.meta.url), "utf8"),
  );
  assert.equal(manifest.options_ui.open_in_tab, true);
  assert.equal(new URL(manifest.options_ui.page, extensionUrl).searchParams.get("view"), "settings");

  type TabOptions = { active: boolean; url?: string };
  type Result = { ok: boolean; payload?: string; error?: string };
  let receive!: (message: object, sender: object, reply: (result: Result) => void) => boolean;
  const workspace = { id: 1, windowId: 1, url: base };
  const unrelated = { id: 2, windowId: 1, url: "https://example.test/?view=settings" };
  const tabs = [workspace, unrelated];
  const focused: number[] = [];
  let denyCreation = false;
  runInNewContext(source, {
    console,
    Error,
    URL,
    chrome: {
      sidePanel: { setPanelBehavior: async () => {} },
      runtime: {
        getURL: (path: string) => new URL(path, extensionUrl).href,
        onMessage: {
          addListener: (listener: typeof receive) => {
            receive = listener;
          },
        },
      },
      tabs: {
        query: async () => tabs,
        create: async ({ url }: TabOptions) => {
          if (denyCreation) throw new Error("Could not create a tab");
          tabs.push({ id: 3, windowId: 2, url: url! });
        },
        update: async (id: number, { url }: TabOptions) => {
          const tab = tabs.find((entry) => entry.id === id);
          assert.ok(tab);
          if (url) tab.url = url;
        },
      },
      windows: {
        update: async (id: number) => {
          focused.push(id);
        },
      },
    },
  });

  const open = (tab: string) =>
    new Promise<Result>((resolve) => {
      const payload = JSON.stringify({
        jsonrpc: "2.0",
        id: 9,
        method: "shell.open_settings",
        params: { tab },
      });
      assert.equal(receive({ type: "operon.rpc.v2", payload }, {}, resolve), true);
    });
  const result = await open("appearance");
  assert.deepEqual(JSON.parse(result.payload!), {
    jsonrpc: "2.0",
    id: 9,
    result: { opened_in_tab: true },
  });
  assert.equal(tabs[2].url, `${base}?host=chrome&view=settings&tab=appearance`);
  assert.equal((await open("connectors")).ok, true);
  assert.equal(tabs.length, 3);
  assert.equal(tabs[2].url, `${base}?host=chrome&view=settings&tab=connectors`);
  assert.deepEqual(focused, [2]);

  tabs.pop();
  denyCreation = true;
  const failure = await open("general");
  assert.equal(failure.ok, false);
  assert.equal(failure.error, "Could not create a tab");
});

test("Chrome routes concurrent panel and settings RPCs with matching page-local IDs", async () => {
  const source = await readFile(
    new URL("../../../chrome/src/background.js", import.meta.url),
    "utf8",
  );
  // Run the real worker with Chrome events and a controllable native host.
  type Frame = {
    jsonrpc: string;
    id?: string | number;
    method?: string;
    params?: unknown;
    result?: unknown;
    error?: unknown;
  };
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
      assert.equal(receivePageMessage({ type: "operon.rpc.v2", payload }, {}, resolve), true);
    });

  const cancel = call("session.cancel");
  const settings = call("settings.get");
  assert.notEqual(sent[0].id, sent[1].id);
  const token = {
    jsonrpc: "2.0",
    method: "session.event",
    params: { session_id: "wrk_stream", event: { type: "TextDelta", text: "Hello" } },
  };
  receiveNativeFrame(token);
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
  receiveNativeFrame({ jsonrpc: "2.0", id: sent[2].id, error: null });
  assert.match((await malformed).error ?? "", /Invalid JSON-RPC response/);

  const interrupted = call("session.cancel");
  disconnectNative();
  assert.match((await interrupted).error ?? "", /disconnected/);
  const retried = call("session.cancel");
  receiveNativeFrame({ jsonrpc: "2.0", id: sent[4].id, result: { ok: true } });
  assert.equal((await retried).ok, true);
  assert.deepEqual(
    notifications.map((message) => JSON.parse((message as { payload: string }).payload)),
    [
      token,
      {
        jsonrpc: "2.0",
        method: "chrome.native_disconnected",
        params: { message: "Native messaging host disconnected" },
      },
    ],
  );

  let stalePageReply: Reply | undefined;
  assert.equal(
    receivePageMessage({ type: "operon.rpc", payload: "{}" }, {}, (reply) => {
      stalePageReply = reply;
    }),
    false,
  );
  assert.match(stalePageReply?.error ?? "", /Reload Operon/);
  assert.equal(sent.length, 5);
});
