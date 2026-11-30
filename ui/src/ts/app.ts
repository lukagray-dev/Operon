/**
 * Main entry point for the shared Operon static UI (`ui/src/index.html`).
 *
 * Boots across Mobile, Desktop, VS Code, and Chrome using the exact same bundle:
 * detects the runtime host, applies `<html data-host="...">`, and initializes
 * the single shared JSON-RPC 2.0 client used by all feature `ipc.ts` modules.
 */

import { applyHostAttribute, detectHost, readBrowserEnvironment } from "./shared/host.js";
import { initRpc } from "./shared/rpc.js";

function bootstrap(): void {
  const host = detectHost(readBrowserEnvironment());
  applyHostAttribute(host);
  initRpc(host);
}

bootstrap();
