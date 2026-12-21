/**
 * End-to-end JSON-RPC 2.0 transport smoke tests against the compiled `operon` binary.
 * Verifies both `--stdio` line framing and `--native-messaging` 4-byte LE framing.
 */

import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import { existsSync, mkdtempSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { dirname, join, resolve } from "node:path";
import test from "node:test";
import { fileURLToPath } from "node:url";

const __dirname = dirname(fileURLToPath(import.meta.url));
const repoRoot = resolve(__dirname, "..");
const binName = process.platform === "win32" ? "operon.exe" : "operon";
const daemonBin = resolve(repoRoot, "target", "debug", binName);

function isolatedDaemonEnv() {
  const dir = mkdtempSync(join(tmpdir(), "operon-e2e-rpc-"));
  return {
    dir,
    env: { ...process.env, OPERON_HOME: dir },
    cleanup: () => rmSync(dir, { recursive: true, force: true }),
  };
}

function readNativeFrames(buf) {
  const frames = [];
  let offset = 0;
  while (offset + 4 <= buf.length) {
    const len = buf.readUInt32LE(offset);
    offset += 4;
    frames.push(JSON.parse(buf.subarray(offset, offset + len).toString("utf8")));
    offset += len;
  }
  assert.equal(offset, buf.length, "trailing bytes in native-messaging stdout");
  return frames;
}

test("operon --stdio frames multiple JSON-RPC 2.0 requests cleanly", (t) => {
  if (!existsSync(daemonBin)) {
    t.skip(`Build daemon first with cargo build -p operon-bridge (${daemonBin})`);
    return;
  }

  const iso = isolatedDaemonEnv();
  try {
    const input = [
      JSON.stringify({ jsonrpc: "2.0", id: 1, method: "test.one", params: {} }),
      JSON.stringify({ jsonrpc: "2.0", id: 2, method: "test.two", params: {} }),
    ].join("\n") + "\n";

    const proc = spawnSync(daemonBin, ["--stdio"], {
      input,
      encoding: "utf8",
      env: iso.env,
    });

    assert.equal(proc.status, 0, proc.stderr);
    const lines = proc.stdout.trim().split(/\r?\n/).map((line) => JSON.parse(line));
    const replies = lines.filter((entry) => entry.id !== undefined);
    assert.equal(replies.length, 2);
    const byId = new Map(replies.map((entry) => [entry.id, entry]));
    assert.equal(byId.get(1)?.jsonrpc, "2.0");
    assert.equal(byId.get(1)?.error?.code, -32601);
    assert.equal(byId.get(2)?.jsonrpc, "2.0");
    assert.equal(byId.get(2)?.error?.code, -32601);
  } finally {
    iso.cleanup();
  }
});

test("operon --native-messaging handles 4-byte LE length-prefixed Chrome frames", (t) => {
  if (!existsSync(daemonBin)) {
    t.skip(`Build daemon first with cargo build -p operon-bridge (${daemonBin})`);
    return;
  }

  const iso = isolatedDaemonEnv();
  try {
    const payload = Buffer.from(
      JSON.stringify({ jsonrpc: "2.0", id: 99, method: "test.chrome", params: {} }),
      "utf8",
    );
    const header = Buffer.alloc(4);
    header.writeUInt32LE(payload.length, 0);

    const proc = spawnSync(daemonBin, ["--native-messaging"], {
      input: Buffer.concat([header, payload]),
      env: iso.env,
    });

    assert.equal(proc.status, 0, proc.stderr?.toString("utf8"));
    const frames = readNativeFrames(proc.stdout);
    const resp = frames.find((f) => f.id === 99);
    assert.ok(resp, "expected reply frame for id 99");
    assert.equal(resp.jsonrpc, "2.0");
    assert.equal(resp.id, 99);
    assert.equal(resp.error.code, -32601);
  } finally {
    iso.cleanup();
  }
});

test("operon handles Windows Chrome Native Messaging origin + --parent-window args", (t) => {
  if (!existsSync(daemonBin)) {
    t.skip(`Build daemon first with cargo build -p operon-bridge (${daemonBin})`);
    return;
  }

  const iso = isolatedDaemonEnv();
  try {
    const payload = Buffer.from(
      JSON.stringify({ jsonrpc: "2.0", id: 101, method: "settings.get", params: {} }),
      "utf8",
    );
    const header = Buffer.alloc(4);
    header.writeUInt32LE(payload.length, 0);

    const proc = spawnSync(
      daemonBin,
      ["chrome-extension://kakafkhbjmimfkfccepjnoieaiopcmpk/", "--parent-window=123456"],
      {
        input: Buffer.concat([header, payload]),
        env: iso.env,
      },
    );

    assert.equal(proc.status, 0, proc.stderr?.toString("utf8"));
    const frames = readNativeFrames(proc.stdout);
    const resp = frames.find((f) => f.id === 101);
    assert.ok(resp, "expected reply frame for id 101");
    assert.equal(resp.jsonrpc, "2.0");
    assert.equal(resp.id, 101);
    assert.ok(resp.result?.app, "expected settings.get result.app payload");
  } finally {
    iso.cleanup();
  }
});
