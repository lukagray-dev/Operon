/**
 * One-click script to compile the shared UI + Rust daemon, stage `apps/chrome/`,
 * launch Chrome with extension debugging enabled, load `apps/chrome/` via CDP
 * (`Extensions.loadUnpacked`), and register `dev.operon.host` Native Messaging
 * with the exact extension ID returned by Chrome. Verify that the running
 * worker can reach the freshly built native host before reporting readiness.
 *
 * Uses built-in Node `fetch` and `WebSocket` (zero extra npm dependencies).
 *
 * Usage:
 *   node scripts/dev/run-chrome.mjs [--release] [--skip-cargo]
 */

import { execFileSync, spawn } from "node:child_process";
import { existsSync, mkdirSync, readFileSync, realpathSync, writeFileSync } from "node:fs";
import { createServer } from "node:net";
import { basename, dirname, resolve } from "node:path";
import { fileURLToPath } from "node:url";
import { findChromeExecutable } from "../lib/chrome-id.mjs";

const __dirname = dirname(fileURLToPath(import.meta.url));
const repoRoot = resolve(__dirname, "..", "..");
const chromeExtDir = realpathSync.native(resolve(repoRoot, "apps", "chrome"));
const devProfileDir = resolve(repoRoot, ".temp", "chrome-cdp-profile");
const cdpPortFile = resolve(devProfileDir, ".cdp-port");

/** Finds an available ephemeral TCP port on localhost for Chrome CDP. */
function allocateFreePort() {
  return new Promise((resolvePort, rejectPort) => {
    const server = createServer();
    server.unref();
    server.on("error", rejectPort);
    server.listen(0, "127.0.0.1", () => {
      const address = server.address();
      if (!address || typeof address === "string") {
        server.close(() => rejectPort(new Error("Failed to allocate TCP port")));
        return;
      }
      const { port } = address;
      server.close((err) => (err ? rejectPort(err) : resolvePort(port)));
    });
  });
}

/** Checks if Chrome CDP is already alive on `port` and returns its WebSocket URL. */
async function tryGetCdpWebSocket(port) {
  try {
    const res = await fetch(`http://127.0.0.1:${port}/json/version`, {
      signal: AbortSignal.timeout(1_000),
    });
    if (res.ok) {
      const info = await res.json();
      if (typeof info.webSocketDebuggerUrl === "string") {
        return info.webSocketDebuggerUrl;
      }
    }
  } catch {
    // Not listening on this port.
  }
  return null;
}

/** Polls Chrome's `/json/version` CDP discovery endpoint until ready. */
async function waitForCdpWebSocket(port, timeoutMs = 15_000) {
  const deadline = Date.now() + timeoutMs;
  while (Date.now() < deadline) {
    const wsUrl = await tryGetCdpWebSocket(port);
    if (wsUrl) {
      return wsUrl;
    }
    await new Promise((r) => setTimeout(r, 150));
  }
  throw new Error(`Timed out waiting for Chrome CDP on port ${port}`);
}

/** Sends a single CDP JSON-RPC command over WebSocket and awaits its reply. */
function sendCdpCommand(wsUrl, method, params) {
  return new Promise((resolveReply, rejectReply) => {
    const ws = new WebSocket(wsUrl);
    const id = 1;
    const timeout = setTimeout(() => {
      rejectReply(new Error(`CDP ${method} timed out`));
      ws.close();
    }, 8_000);

    ws.addEventListener("open", () => {
      ws.send(JSON.stringify({ id, method, params }));
    });

    ws.addEventListener("message", (event) => {
      const msg = JSON.parse(String(event.data));
      if (msg.id !== id) {
        return;
      }
      ws.close();
      if (msg.error) {
        rejectReply(new Error(`CDP ${method} error ${msg.error.code}: ${msg.error.message}`));
      } else {
        resolveReply(msg.result);
      }
    });

    ws.addEventListener("error", () => {
      rejectReply(new Error(`CDP WebSocket connection failed (${wsUrl})`));
    });
    ws.addEventListener("close", () => {
      clearTimeout(timeout);
      rejectReply(new Error(`CDP ${method} connection closed`));
    });
  });
}

async function verifyExtensionConnection(browserWsUrl, extensionId) {
  const checkUrl = `chrome-extension://${extensionId}/ui/index.html?host=chrome&view=settings&mock=1`;
  const { targetId } = await sendCdpCommand(browserWsUrl, "Target.createTarget", {
    url: checkUrl,
    background: true,
  });
  const targetList = new URL("/json/list", browserWsUrl.replace(/^ws:/, "http:"));
  const frame = JSON.stringify({ jsonrpc: "2.0", id: 1, method: "system.info" });
  const message = JSON.stringify({ type: "operon.rpc.v2", payload: frame });
  try {
    const expires = Date.now() + 8_000;
    while (Date.now() < expires) {
      const response = await fetch(targetList, { signal: AbortSignal.timeout(1_000) });
      const tabs = await response.json();
      const tab = tabs.find((entry) => entry.id === targetId && entry.url === checkUrl);
      if (tab?.webSocketDebuggerUrl) {
        const { result } = await sendCdpCommand(tab.webSocketDebuggerUrl, "Runtime.evaluate", {
          expression: `(async () => {
            if (globalThis.chrome?.runtime?.id !== ${JSON.stringify(extensionId)}) return {};
            try {
              const reply = await chrome.runtime.sendMessage(${message});
              if (!reply) return { stale: true };
              if (!reply.ok) return { error: reply.error };
              const response = JSON.parse(reply.payload);
              return { ready: response.jsonrpc === "2.0" && response.id === 1 && !!response.result };
            } catch {
              return { stale: true };
            }
          })()`,
          awaitPromise: true,
          returnByValue: true,
        });
        if (result?.value?.ready) return;
        if (result?.value?.error) throw new Error(result.value.error);
        if (result?.value?.stale) break;
      }
      await new Promise((resolve) => setTimeout(resolve, 150));
    }
    throw new Error(
      "The current Operon worker did not respond. In the launched browser, open Extensions, turn on Developer mode, and reload Operon.",
    );
  } finally {
    await sendCdpCommand(browserWsUrl, "Target.closeTarget", { targetId }).catch(() => {});
  }
}

// 1. Build UI, Rust `operon` daemon, and stage `apps/chrome/{ui,bin}`.
const buildArgs = [resolve(__dirname, "..", "build", "build-all.mjs")];
if (process.argv.includes("--release")) {
  buildArgs.push("--release");
}
if (process.argv.includes("--skip-cargo")) {
  buildArgs.push("--skip-cargo");
}
execFileSync(process.execPath, buildArgs, { cwd: repoRoot, stdio: "inherit" });

// 2. Reuse an already-open CDP Chrome session if available, otherwise launch one.
mkdirSync(devProfileDir, { recursive: true });
let wsUrl = null;

if (existsSync(cdpPortFile)) {
  const savedPort = Number(readFileSync(cdpPortFile, "utf8").trim());
  if (Number.isInteger(savedPort) && savedPort > 0) {
    wsUrl = await tryGetCdpWebSocket(savedPort);
  }
}

if (!wsUrl) {
  const browserBin = findChromeExecutable();
  if (!browserBin) {
    console.error(
      "[run-chrome] Could not find Chrome or Edge. Load apps/chrome manually via chrome://extensions.",
    );
    process.exit(1);
  }

  const cdpPort = await allocateFreePort();
  writeFileSync(cdpPortFile, String(cdpPort), "utf8");
  const extensionsUrl = /^msedge(?:\.exe)?$/i.test(basename(browserBin))
    ? "edge://extensions/"
    : "chrome://extensions/";

  const browserArgs = [
    `--user-data-dir=${devProfileDir}`,
    `--remote-debugging-port=${cdpPort}`,
    "--enable-unsafe-extension-debugging",
    "--no-first-run",
    "--no-default-browser-check",
    extensionsUrl,
  ];

  console.log(`[run-chrome] Launching ${browserBin} (CDP port ${cdpPort})...`);
  const child = spawn(browserBin, browserArgs, {
    detached: true,
    stdio: "ignore",
  });
  child.unref();

  wsUrl = await waitForCdpWebSocket(cdpPort);
} else {
  console.log("[run-chrome] Reusing active Chrome CDP session...");
}

// 3. Load/reload `apps/chrome` via `Extensions.loadUnpacked` (Chrome 137+ official mechanism).
const loadResult = await sendCdpCommand(wsUrl, "Extensions.loadUnpacked", {
  path: chromeExtDir,
});

const extensionId = loadResult?.id;
if (!extensionId || !/^[a-p]{32}$/.test(extensionId)) {
  throw new Error(`Unexpected extension ID from CDP: ${JSON.stringify(loadResult)}`);
}

console.log(`[run-chrome] Loaded Operon extension ID: ${extensionId}`);

// 4. Register Native Messaging host with the exact extension ID returned by Chrome.
execFileSync(
  process.execPath,
  [resolve(__dirname, "..", "tools", "register-chrome-host.mjs"), extensionId],
  { cwd: repoRoot, stdio: "inherit" },
);

try {
  await verifyExtensionConnection(wsUrl, extensionId);
} catch (err) {
  console.error(`[run-chrome] ${err.message}`);
  process.exit(1);
}
console.log("[run-chrome] Ready. The extension worker and Native Messaging host responded.");
