/**
 * Chrome / Edge MV3 background service worker for Operon.
 *
 * - Opens the Operon Side Panel when the user clicks the toolbar action icon.
 * - Maintains a persistent `chrome.runtime.connectNative("dev.operon.host")` port
 *   to `operon --native-messaging`, correlating JSON-RPC 2.0 replies by `id` and
 *   broadcasting unsolicited `storage.changed` / `session.event` notifications to
 *   all open Side Panel and Settings extension pages.
 * - Intercepts `shell.open_settings` and `shell.open_external` cleanly.
 */

const NATIVE_HOST_NAME = "dev.operon.host";

/** @type {chrome.runtime.Port | null} */
let nativePort = null;

/** @type {Map<string, (resp: { ok: boolean; payload?: string; error?: string }) => void>} */
const pendingRequests = new Map();

function toIdKey(id) {
  if (typeof id === "number" && Number.isFinite(id)) {
    return `n:${id}`;
  }
  if (typeof id === "string" && id.length > 0) {
    return `s:${id}`;
  }
  return null;
}

function rejectAllPending(reason) {
  for (const [key, respond] of pendingRequests.entries()) {
    pendingRequests.delete(key);
    respond({ ok: false, error: reason });
  }
}

/**
 * Lazily connects to `dev.operon.host` via persistent Native Messaging so streaming
 * notifications (`session.event`, `storage.changed`) and concurrent RPCs flow freely.
 */
function ensureNativePort() {
  if (nativePort) {
    return nativePort;
  }

  const port = chrome.runtime.connectNative(NATIVE_HOST_NAME);

  port.onMessage.addListener((msg) => {
    if (!msg || typeof msg !== "object") {
      return;
    }

    const key = toIdKey(msg.id);
    if (key && pendingRequests.has(key)) {
      const respond = pendingRequests.get(key);
      pendingRequests.delete(key);
      respond({
        ok: true,
        payload: JSON.stringify(msg),
      });
      return;
    }

    // Unsolicited JSON-RPC 2.0 notification (`storage.changed`, `session.event`, etc.).
    if (!key && typeof msg.method === "string") {
      chrome.runtime
        .sendMessage({
          type: "operon.rpc.notification",
          payload: JSON.stringify(msg),
        })
        .catch(() => {
          // Ignore when no Side Panel or Settings tab is currently listening.
        });
    }
  });

  port.onDisconnect.addListener(() => {
    const errMsg = chrome.runtime.lastError
      ? `${chrome.runtime.lastError.message} (Run scripts/register-chrome-host.mjs with your extension ID)`
      : "Native messaging host disconnected";
    nativePort = null;
    rejectAllPending(errMsg);
  });

  nativePort = port;
  return port;
}

// Open the side panel immediately on toolbar click.
chrome.sidePanel
  .setPanelBehavior({ openPanelOnActionClick: true })
  .catch((err) => {
    console.warn("[operon-chrome] Could not configure sidePanel behavior:", err);
  });

chrome.runtime.onMessage.addListener((message, _sender, sendResponse) => {
  if (!message || message.type !== "operon.rpc" || typeof message.payload !== "string") {
    return false;
  }

  let parsedRequest;
  try {
    parsedRequest = JSON.parse(message.payload);
  } catch (err) {
    sendResponse({
      ok: false,
      error: `Invalid JSON-RPC payload: ${err instanceof Error ? err.message : String(err)}`,
    });
    return false;
  }

  // Open Operon Settings in a full browser tab instead of the narrow Chrome Side Panel.
  if (parsedRequest && parsedRequest.method === "shell.open_settings") {
    const tabParam =
      parsedRequest.params && typeof parsedRequest.params.tab === "string"
        ? `&tab=${encodeURIComponent(parsedRequest.params.tab)}`
        : "";
    const settingsUrl = chrome.runtime.getURL(`ui/index.html?host=chrome&view=settings${tabParam}`);
    chrome.tabs.create({ url: settingsUrl }, () => {
      sendResponse({
        ok: true,
        payload: JSON.stringify({
          jsonrpc: "2.0",
          id: parsedRequest.id ?? null,
          result: { opened_in_tab: true },
        }),
      });
    });
    return true;
  }

  // Open validated HTTPS links directly in a new Chrome tab.
  if (parsedRequest && parsedRequest.method === "shell.open_external") {
    const rawUrl =
      parsedRequest.params && typeof parsedRequest.params.url === "string"
        ? parsedRequest.params.url.trim()
        : "";
    if (!rawUrl.startsWith("https://") || rawUrl.length <= "https://".length) {
      sendResponse({
        ok: true,
        payload: JSON.stringify({
          jsonrpc: "2.0",
          id: parsedRequest.id ?? null,
          error: { code: -32602, message: "only https:// URLs are permitted" },
        }),
      });
      return false;
    }
    chrome.tabs.create({ url: rawUrl }, () => {
      sendResponse({
        ok: true,
        payload: JSON.stringify({
          jsonrpc: "2.0",
          id: parsedRequest.id ?? null,
          result: { ok: true },
        }),
      });
    });
    return true;
  }

  const key = toIdKey(parsedRequest?.id);
  try {
    const port = ensureNativePort();
    if (key) {
      pendingRequests.set(key, sendResponse);
      port.postMessage(parsedRequest);
      return true;
    }
    port.postMessage(parsedRequest);
    sendResponse({ ok: true, payload: "" });
    return false;
  } catch (err) {
    if (key) {
      pendingRequests.delete(key);
    }
    sendResponse({
      ok: false,
      error: `${err instanceof Error ? err.message : String(err)} (Run scripts/register-chrome-host.mjs with your extension ID)`,
    });
    return false;
  }
});
