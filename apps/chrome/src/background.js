/**
 * Chrome / Edge MV3 background service worker for Operon.
 *
 * - Opens the Operon Side Panel when the user clicks the toolbar action icon.
 * - Forwards `operon.rpc` messages from `ui/index.html` to the native `operon`
 *   daemon (`dev.operon.host`) via Chrome Native Messaging.
 */

const NATIVE_HOST_NAME = "dev.operon.host";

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

  // Chrome automatically encodes/decodes the 4-byte LE Native Messaging frame
  // when passing JSON objects to `sendNativeMessage`.
  chrome.runtime.sendNativeMessage(NATIVE_HOST_NAME, parsedRequest, (reply) => {
    const lastError = chrome.runtime.lastError;
    if (lastError) {
      sendResponse({
        ok: false,
        error: `${lastError.message} (Run scripts/register-chrome-host.mjs with your extension ID)`,
      });
      return;
    }

    sendResponse({
      ok: true,
      payload: JSON.stringify(reply),
    });
  });

  // Keep the message channel open until `sendNativeMessage` invokes its callback.
  return true;
});
