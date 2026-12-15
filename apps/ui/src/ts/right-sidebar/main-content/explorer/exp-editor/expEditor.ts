/**
 * VS Code-Style Code Editor Pane Renderer
 * (`apps/ui/src/ts/right-sidebar/main-content/explorer/exp-editor/expEditor.ts`).
 *
 * Displays line-numbered syntax-highlighted file content (via bundled `window.hljs`)
 * alongside a clean status bar and empty/pending states.
 */

import { escapeHtml } from "../../../../main-content/messages/markdown/parser.js";
import { detectLanguageFromPath } from "../../../../main-content/messages/asistant/work-group/diff-utils.js";
import { messagesState } from "../../../../main-content/messages/shared/state.js";
import { extractFileContentFromSession } from "./state.js";

function createIcon(iconClass: string): HTMLSpanElement {
  const icon = document.createElement("span");
  icon.className = `ui-icon ${iconClass}`;
  icon.setAttribute("aria-hidden", "true");
  return icon;
}

function highlightLineSafe(lineContent: string, lang: string): string {
  if (!lineContent || lineContent.trim().length === 0) {
    return "&nbsp;";
  }
  const hljs = typeof window !== "undefined" ? window.hljs : undefined;
  if (hljs && lang && lang !== "text") {
    try {
      const res = hljs.highlight(lineContent, { language: lang, ignoreIllegals: true });
      return res.value || escapeHtml(lineContent);
    } catch {
      // Fall back to escaped plain text.
    }
  }
  return escapeHtml(lineContent);
}

/** Renders the right-hand VS Code-style Editor pane inside `parent`. */
export function renderExplorerEditor(parent: HTMLElement, filePath: string | undefined): void {
  const editor = document.createElement("section");
  editor.className = "editor-pane";
  editor.setAttribute("aria-label", "File Editor");

  if (!filePath) {
    const empty = document.createElement("div");
    empty.className = "editor-empty-state";
    empty.appendChild(createIcon("icon-right-sidebar-code"));
    const title = document.createElement("div");
    title.className = "editor-empty-title";
    title.textContent = "Select a file to open";
    const sub = document.createElement("div");
    sub.className = "editor-empty-subtitle";
    sub.textContent = "Choose any file from the Explorer on the left.";
    empty.append(title, sub);
    editor.appendChild(empty);
    parent.appendChild(editor);
    return;
  }

  const sessionMatch = extractFileContentFromSession(messagesState.getItems(), filePath);
  const lang = sessionMatch?.language ?? detectLanguageFromPath(filePath);

  if (sessionMatch) {
    const codeScroll = document.createElement("div");
    codeScroll.className = "editor-code-scroll";

    const lines = sessionMatch.content.split(/\r?\n/);
    lines.forEach((lineText, idx) => {
      const row = document.createElement("div");
      row.className = "editor-code-line";

      const num = document.createElement("span");
      num.className = "editor-line-num";
      num.textContent = String(idx + 1);

      const code = document.createElement("span");
      code.className = "editor-line-code";
      code.innerHTML = highlightLineSafe(lineText, lang);

      row.append(num, code);
      codeScroll.appendChild(row);
    });

    editor.appendChild(codeScroll);
  } else {
    const pending = document.createElement("div");
    pending.className = "editor-empty-state";
    pending.appendChild(createIcon("icon-right-sidebar-code"));
    const title = document.createElement("div");
    title.className = "editor-empty-title";
    title.textContent = filePath;
    const sub = document.createElement("div");
    sub.className = "editor-empty-subtitle";
    sub.textContent =
      "Editor shell ready. Live disk read/write will connect in the backend wiring step.";
    pending.append(title, sub);
    editor.appendChild(pending);
  }

  const statusBar = document.createElement("div");
  statusBar.className = "editor-status-bar";
  const leftInfo = document.createElement("span");
  leftInfo.className = "editor-status-item";
  leftInfo.textContent = filePath;
  const rightInfo = document.createElement("span");
  rightInfo.className = "editor-status-item";
  rightInfo.textContent = `${lang.toUpperCase()} · ${sessionMatch ? "Session preview" : "Pending backend read"}`;
  statusBar.append(leftInfo, rightInfo);
  editor.appendChild(statusBar);

  parent.appendChild(editor);
}
