/**
 * Main entry point for the shared Operon static UI (`ui/src/index.html`).
 *
 * Boots across Mobile, Desktop, VS Code, and Chrome using the exact same bundle:
 * detects the runtime host, applies `<html data-host="...">`, initializes
 * the single shared JSON-RPC 2.0 client used by all feature `ipc.ts` modules,
 * and mounts host-appropriate components (such as the Desktop-only titlebar).
 */

import { applyHostAttribute, detectHost, readBrowserEnvironment } from "./shared/host.js";
import { initRpc } from "./shared/rpc.js";
import { initTitlebar } from "./titlebar/titlebar.js";

function bootstrap(): void {
  const host = detectHost(readBrowserEnvironment());
  applyHostAttribute(host);
  initRpc(host);
  initTitlebar(host);
}

bootstrap();
