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
import { appState } from "../../../../shared/state.js";
import { readFile, type FileTarget } from "./ipc.js";
import { verifiedLines, extractFileContentFromSession } from "./state.js";

// Reuse the mounted editor across conversation deltas and directory page arrivals.
let view: { key: string; editor: HTMLElement } | undefined;
let target: FileTarget | undefined;
export function invalidateEditor() {
  view = undefined;
}
export function clearReadTarget() {
  target = undefined;
  invalidateEditor();
}
export function setReadTarget(next: FileTarget) {
  target = next;
  invalidateEditor();
}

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
  const session_id = appState.getActiveSessionId();
  const key = JSON.stringify([session_id, appState.getActiveWorkspaceDir(), filePath]);
  if (view?.key === key) {
    parent.append(view.editor);
    return;
  }
  const editor = document.createElement("section");
  view = { key, editor };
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

  parent.append(editor);
  const lang = detectLanguageFromPath(filePath);
  const request =
    target?.path === filePath && target.session_id === session_id ? target : undefined;
  async function load() {
    editor.textContent = "Loading file...";
    try {
      const desktop = appState.getHostKind() === "desktop";
      const content =
        desktop && session_id
          ? (await readFile(request ?? { session_id, path: filePath!, ranges: [] })).text
          : extractFileContentFromSession(messagesState.getItems(), filePath!)?.content;
      if (content === undefined) throw new Error("No file preview available.");
      const { highlight, changed } = await verifiedLines(content, request?.ranges ?? []);
      if (view?.editor !== editor) return;
      editor.replaceChildren();
      if (changed || (request && !request.ranges.length)) {
        const note = document.createElement("div");
        note.className = "review-status-banner";
        const msg = document.createElement("span");
        const storedText = request?.storedExcerpt;
        msg.textContent = storedText
          ? "Some original lines could not be verified against the current file."
          : "Some original lines could not be verified. View the original excerpt in the conversation.";
        note.append(msg);
        if (storedText) {
          const excerptWrap = document.createElement("pre");
          excerptWrap.className = "editor-stored-excerpt";
          excerptWrap.textContent = storedText;
          excerptWrap.hidden = true;
          const toggle = document.createElement("button");
          toggle.type = "button";
          toggle.className = "editor-banner-btn";
          toggle.textContent = "View original excerpt";
          toggle.addEventListener("click", () => {
            excerptWrap.hidden = !excerptWrap.hidden;
            toggle.textContent = excerptWrap.hidden
              ? "View original excerpt"
              : "Hide original excerpt";
          });
          note.append(toggle);
          editor.append(note, excerptWrap);
        } else {
          editor.append(note);
        }
      }
      const codeScroll = document.createElement("div");
      codeScroll.className = "editor-code-scroll";

      const lines = content.split(/\r?\n/);
      if (lines.length > 50000) throw new Error("File exceeds the 50,000-line preview limit.");
      lines.forEach((lineText, idx) => {
        const row = document.createElement("div");
        row.className = "editor-code-line";
        if (highlight.has(idx + 1)) row.classList.add("is-read");

        const num = document.createElement("span");
        num.className = "editor-line-num";
        num.textContent = String(idx + 1);

        const code = document.createElement("span");
        code.className = "editor-line-code";
        if (lines.length > 3000 || lineText.length > 3000) code.textContent = lineText;
        else code.innerHTML = highlightLineSafe(lineText, lang);

        row.append(num, code);
        codeScroll.appendChild(row);
      });

      editor.appendChild(codeScroll);
      requestAnimationFrame(() => {
        if (editor.isConnected)
          codeScroll.querySelector(".is-read")?.scrollIntoView({ block: "center" });
      });
      const statusBar = document.createElement("div");
      statusBar.className = "editor-status-bar";
      const leftInfo = document.createElement("span");
      leftInfo.className = "editor-status-item";
      leftInfo.textContent = filePath!;
      const rightInfo = document.createElement("span");
      rightInfo.className = "editor-status-item";
      rightInfo.textContent = `${lang.toUpperCase()} · ${desktop ? "Workspace file" : "Session preview"}`;
      statusBar.append(leftInfo, rightInfo);
      editor.appendChild(statusBar);
    } catch (error) {
      if (view?.editor !== editor) return;
      const retry = document.createElement("button");
      retry.type = "button";
      retry.className = "editor-banner-btn";
      retry.textContent = "Retry";
      retry.onclick = () => void load();

      if (request?.storedExcerpt) {
        const banner = document.createElement("div");
        banner.className = "review-status-banner";
        const msg = document.createElement("span");
        msg.textContent = `Live file unavailable (${error instanceof Error ? error.message : String(error)}). Showing stored result.`;
        banner.append(msg, retry);
        const stored = document.createElement("pre");
        stored.className = "editor-stored-excerpt";
        stored.textContent = request.storedExcerpt;
        editor.replaceChildren(banner, stored);
        return;
      }

      const message = document.createElement("div");
      message.className = "editor-empty-state";
      message.append(error instanceof Error ? error.message : String(error), retry);
      editor.replaceChildren(message);
    }
  }
  void load();
}
