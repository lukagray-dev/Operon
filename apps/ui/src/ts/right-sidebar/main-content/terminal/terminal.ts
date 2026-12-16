/**
 * Right Sidebar Terminal Coordinator
 * (`apps/ui/src/ts/right-sidebar/main-content/terminal/terminal.ts`).
 *
 * Composes the two-column Terminal workspace inside `#right-sidebar-main`:
 * - Left (`main-content/`): Interactive terminal viewport (`terminalMain.ts`).
 * - Right (`right-sidebar/`): Collapsible `Terminals` drawer (`terminalSidebar.ts`).
 */

import { appState } from "../../../shared/state.js";
import { renderTerminalMainContent } from "./main-content/terminalMain.js";
import { renderTerminalRightSidebar } from "./right-sidebar/terminalSidebar.js";
import { terminalState } from "./state.js";

/** Renders the complete Terminal panel inside `#right-sidebar-main`. */
export function renderTerminalView(container: HTMLElement): void {
  terminalState.ensureDefaultTerminal(appState.getActiveWorkspaceDir());
  const model = terminalState.getDisplayModel();

  // Updating the drawer or shell title must leave the xterm element connected.
  let shell = container.querySelector<HTMLElement>(":scope > .terminal-workspace-shell");
  if (!shell) {
    shell = document.createElement("div");
    shell.className = "terminal-workspace-shell";
    container.replaceChildren(shell);
  }

  renderTerminalMainContent(shell, model.activeTerminal);
  shell.querySelector(".terminal-sidebar-pane")?.remove();
  renderTerminalRightSidebar(shell, model);
}
