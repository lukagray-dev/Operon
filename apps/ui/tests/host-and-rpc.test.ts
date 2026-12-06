/**
 * Unit tests for shared UI host detection and JSON-RPC 2.0 client correlation.
 */

import assert from "node:assert/strict";
import test from "node:test";
import { detectHost } from "../src/ts/shared/host.js";
import { getRpc, initRpc, RpcClient, type RawRpcTransport } from "../src/ts/shared/rpc.js";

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
  await assert.rejects(
    () => client.call("unknown.method"),
    /RPC -32601: method not found/,
  );
});

test("initRpc and getRpc return the same singleton client instance", () => {
  assert.throws(() => getRpc(), /not been initialized/);
  const first = initRpc("desktop");
  const second = initRpc("desktop");
  assert.equal(first, second);
  assert.equal(getRpc(), first);
});
