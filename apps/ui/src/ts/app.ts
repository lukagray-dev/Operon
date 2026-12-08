/**
 * Main entry point for the shared Operon static UI (`apps/ui/src/index.html`).
 *
 * Boots across Mobile, Desktop, VS Code, and Chrome using the exact same bundle:
 * detects the runtime host, applies `<html data-host="...">`, configures
 * host-specific defaults (`appState.initHostDefaults`), initializes the single
 * shared JSON-RPC 2.0 client, and mounts host-appropriate UI modules.
 */

import { initLeftSidebar } from "./left-sidebar/sidebar.js";
import { initEmptyState } from "./main-content/empty-state/emptyState.js";
import { initInputPanel } from "./main-content/input/input.js";
import { initMessages } from "./main-content/messages/messages.js";
import { initTopbar } from "./main-content/topbar/topbar.js";
import { applyHostAttribute, detectHost, readBrowserEnvironment } from "./shared/host.js";
import { initRpc } from "./shared/rpc.js";
import { appState } from "./shared/state.js";
import { initTooltips } from "./shared/tooltip.js";
import { initTitlebar } from "./titlebar/titlebar.js";

function bootstrap(): void {
  const host = detectHost(readBrowserEnvironment());
  applyHostAttribute(host);
  appState.initHostDefaults(host);
  initRpc(host);
  initTitlebar(host);
  initLeftSidebar(host);
  initTopbar(host);
  initEmptyState(host);
  initMessages(host);
  initInputPanel(host);
  initTooltips();
}

bootstrap();
