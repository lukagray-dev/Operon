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
import { initSummaryPanel } from "./main-content/summary-panel/summaryPanel.js";
import { initTopbar } from "./main-content/topbar/topbar.js";
import { initRightSidebar } from "./right-sidebar/rightSidebar.js";
import { initRemoteCockpit } from "./remote/cockpit.js";
import { initSettings } from "./settings/settings.js";
import { initMobileNavigation } from "./shared/mobileNav.js";
import {
  applyHostAttribute,
  applyViewAttribute,
  detectHost,
  detectHostWorkspaceDir,
  detectInitialSettingsTab,
  detectViewKind,
  readBrowserEnvironment,
} from "./shared/host.js";
import { initRpc } from "./shared/rpc.js";
import { appState } from "./shared/state.js";
import { initTooltips } from "./shared/tooltip.js";
import { initTitlebar } from "./titlebar/titlebar.js";

function bootstrap(): void {
  const env = readBrowserEnvironment();
  const host = detectHost(env);
  const viewKind = detectViewKind(env);
  const initialSettingsTab = detectInitialSettingsTab(env);
  const hostWorkspaceDir = detectHostWorkspaceDir(env);

  applyHostAttribute(host);
  applyViewAttribute(viewKind);
  appState.initHostDefaults(host, viewKind, initialSettingsTab, hostWorkspaceDir);
  initRpc(host);

  if (host === "vscode" && typeof window !== "undefined") {
    window.addEventListener("message", (event: MessageEvent) => {
      const payload = event.data as { type?: string; workspaceDir?: string | null } | null;
      if (payload?.type === "operon.host.workspace_context") {
        appState.setHostWorkspaceDir(payload.workspaceDir ?? null);
      }
    });
  }

  if (viewKind === "settings") {
    document.title = "Operon Settings";
    initSettings(host, viewKind);
    initTooltips();
    return;
  }

  initTitlebar(host);
  initLeftSidebar(host);
  initTopbar(host);
  initEmptyState(host);
  initMessages(host);
  initInputPanel(host);
  initSummaryPanel(host);
  initRightSidebar(host);
  initRemoteCockpit(host);
  initSettings(host, viewKind);
  initMobileNavigation(host);
  initTooltips();
}

bootstrap();
