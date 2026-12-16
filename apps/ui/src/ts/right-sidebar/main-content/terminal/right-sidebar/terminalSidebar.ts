/**
 * Terminal Right Sidebar Renderer
 * (`apps/ui/src/ts/right-sidebar/main-content/terminal/right-sidebar/terminalSidebar.ts`).
 *
 * Displays active terminal instances on the right side of the Terminal panel
 * (`Terminals` header + `+` new shell button + selectable shell rows with close/kill
 * controls), matching the visual design while excluding Background Tasks.
 */

import { appState } from "../../../../shared/state.js";
import { terminalState } from "../state.js";
import type { TerminalDisplayModel } from "../types.js";

function createIcon(iconClass: string): HTMLSpanElement {
  const icon = document.createElement("span");
  icon.className = `ui-icon ${iconClass}`;
  icon.setAttribute("aria-hidden", "true");
  return icon;
}

/** Renders the `Terminals` drawer pane on the right side of the Terminal view. */
export function renderTerminalRightSidebar(parent: HTMLElement, model: TerminalDisplayModel): void {
  if (!model.sidebarOpen) {
    return;
  }

  const aside = document.createElement("aside");
  aside.className = "terminal-sidebar-pane";
  aside.setAttribute("aria-label", "Terminals");

  const header = document.createElement("div");
  header.className = "terminal-sidebar-header";

  const heading = document.createElement("span");
  heading.className = "terminal-sidebar-heading";
  heading.textContent = "Terminals";
  header.appendChild(heading);

  const addBtn = document.createElement("button");
  addBtn.id = "btn-terminal-sidebar-new";
  addBtn.type = "button";
  addBtn.className = "terminal-sidebar-icon-btn";
  addBtn.title = "New Terminal";
  addBtn.setAttribute("aria-label", "New Terminal");
  addBtn.appendChild(createIcon("icon-right-sidebar-plus"));
  addBtn.addEventListener("click", () => {
    terminalState.createTerminal(appState.getActiveWorkspaceDir());
  });
  header.appendChild(addBtn);

  aside.appendChild(header);

  const list = document.createElement("div");
  list.className = "terminal-sidebar-list";
  list.setAttribute("role", "listbox");
  list.setAttribute("aria-label", "Open terminals");

  if (model.terminals.length === 0) {
    const empty = document.createElement("div");
    empty.className = "terminal-sidebar-empty";
    empty.textContent = "No terminals open.";
    list.appendChild(empty);
  } else {
    for (const term of model.terminals) {
      const isActive = term.id === model.activeTerminalId;
      const row = document.createElement("div");
      row.className = `terminal-sidebar-item ${isActive ? "is-active" : ""}`;
      row.setAttribute("role", "option");
      row.setAttribute("aria-selected", String(isActive));
      row.dataset.terminalId = term.id;
      row.tabIndex = 0;
      row.title = term.cwd ? `${term.title} (${term.cwd})` : term.title;

      row.appendChild(createIcon("icon-right-sidebar-terminal"));

      const label = document.createElement("span");
      label.className = "terminal-sidebar-item-label";
      label.textContent = term.title;
      row.appendChild(label);

      const closeBtn = document.createElement("button");
      closeBtn.type = "button";
      closeBtn.className = "terminal-sidebar-item-close";
      closeBtn.title = `Kill ${term.title}`;
      closeBtn.setAttribute("aria-label", `Kill ${term.title}`);
      closeBtn.appendChild(createIcon("icon-right-sidebar-close"));
      closeBtn.addEventListener("click", (event) => {
        event.stopPropagation();
        terminalState.closeTerminal(term.id);
      });
      row.appendChild(closeBtn);

      row.addEventListener("click", () => {
        terminalState.selectTerminal(term.id);
      });

      row.addEventListener("keydown", (event: KeyboardEvent) => {
        if (event.key === "Enter" || event.key === " ") {
          event.preventDefault();
          terminalState.selectTerminal(term.id);
        }
      });

      list.appendChild(row);
    }
  }

  aside.appendChild(list);
  parent.appendChild(aside);
}
