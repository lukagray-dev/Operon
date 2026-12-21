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
import { readFile, saveFile, type FileTarget } from "./ipc.js";
import {
  editorLineEnding,
  verifiedLines,
  extractFileContentFromSession,
  ExplorerDraftStore,
  type ExplorerDraft,
} from "./state.js";

// Reuse the mounted editor across conversation deltas and directory page arrivals.
let view: { key: string; editor: HTMLElement } | undefined;
let target: FileTarget | undefined;
const drafts = new ExplorerDraftStore();
const mountedDraftUpdates = new WeakMap<ExplorerDraft, () => void>();
const draftListeners = new Set<() => void>();

function fileKey(sessionId: string | null, workspaceDir: string | null, path?: string) {
  return JSON.stringify([sessionId, workspaceDir, path]);
}

export function hasUnsavedExplorerFile(path: string, workspaceDir: string | null): boolean {
  return Boolean(drafts.get(fileKey(appState.getActiveSessionId(), workspaceDir, path)));
}

export function onExplorerDraftChange(listener: () => void): void {
  draftListeners.add(listener);
}

function updateDraft(key: string, draft: ExplorerDraft): void {
  const indicatorChanged = drafts.update(key, draft);
  mountedDraftUpdates.get(draft)?.();
  // Update the tab only on transitions, leaving the editor and its undo stack mounted.
  if (indicatorChanged) for (const listener of draftListeners) listener();
}

export function discardExplorerDraft(path: string, workspaceDir: string | null): void {
  const key = fileKey(appState.getActiveSessionId(), workspaceDir, path);
  if (!drafts.discard(key)) return;
  if (view?.key === key) view = undefined;
  for (const listener of draftListeners) listener();
}

export function invalidateEditor() {
  if (view && !drafts.get(view.key)) view = undefined;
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

function mountDraft(
  editor: HTMLElement,
  key: string,
  filePath: string,
  sessionId: string,
  draft: ExplorerDraft,
  verified: ReadonlySet<number>,
): HTMLTextAreaElement {
  const input = document.createElement("textarea");
  input.className = "editor-input";
  input.setAttribute("aria-label", `Edit ${filePath}`);
  input.spellcheck = false;
  input.wrap = "off";
  input.value = draft.text;
  const buffer = document.createElement("div");
  buffer.className = "editor-buffer";
  const paint = document.createElement("pre");
  paint.className = "editor-buffer-paint";
  paint.setAttribute("aria-hidden", "true");
  buffer.append(paint, input);
  const language = detectLanguageFromPath(filePath);
  const highlighter = window.hljs;
  let paintedText: string | undefined;
  let paintFrame: number | undefined;
  const positionPaint = () => {
    paint.style.transform = `translate(${-input.scrollLeft}px, ${-input.scrollTop}px)`;
  };
  const renderSyntax = () => {
    paintFrame = undefined;
    if (paintedText !== input.value) {
      paintedText = input.value;
      // Highlight the whole source so multiline strings and comments keep
      // their state. Very large files continue to use the native text layer.
      const supported = highlighter?.getLanguage?.(language) && paintedText.length <= 200_000;
      input.classList.toggle("is-highlighted", Boolean(supported));
      paint.hidden = !supported;
      if (supported && highlighter) {
        try {
          paint.innerHTML = highlighter.highlight(paintedText, {
            language,
            ignoreIllegals: true,
          }).value;
        } catch {
          paint.textContent = paintedText;
        }
      }
    }
    positionPaint();
  };
  input.addEventListener("scroll", positionPaint);

  const footer = document.createElement("div");
  footer.className = "editor-status-bar";
  const status = document.createElement("span");
  status.className = "editor-status-item";
  status.setAttribute("role", "status");
  const pathLabel = document.createElement("span");
  pathLabel.className = "editor-status-item";
  pathLabel.textContent = filePath;
  pathLabel.title = filePath;

  const verifiedText = draft.text;
  let readBackground = "";
  const renderStatus = () => {
    status.textContent = draft.status || (draft.text !== draft.saved ? "Unsaved changes" : "");
    status.title = status.textContent;
    input.style.backgroundImage = draft.text === verifiedText ? readBackground : "";
  };
  mountedDraftUpdates.set(draft, renderStatus);
  input.oninput = () => {
    draft.text = input.value;
    if (!draft.saving) draft.status = "";
    updateDraft(key, draft);
    if (paintFrame === undefined) paintFrame = requestAnimationFrame(renderSyntax);
  };
  async function save() {
    if (draft.saving || draft.text === draft.saved) return;
    const submitted = draft.text;
    draft.saving = true;
    draft.status = "Saving…";
    updateDraft(key, draft);
    try {
      const result = await saveFile(
        sessionId,
        draft.path,
        draft.revision,
        submitted.replace(/\n/g, draft.lineEnding),
      );
      draft.revision = result.revision;
      draft.saved = submitted;
      draft.status = draft.text === submitted ? "Saved" : "Unsaved changes";
    } catch (error) {
      draft.status = error instanceof Error ? error.message : String(error);
    } finally {
      draft.saving = false;
      updateDraft(key, draft);
    }
  }
  input.onkeydown = (event) => {
    if (!(event.ctrlKey || event.metaKey) || event.key.toLowerCase() !== "s") return;
    event.preventDefault();
    event.stopPropagation();
    void save();
  };
  footer.append(pathLabel, status);
  editor.append(buffer, footer);
  renderSyntax();
  if (verified.size) {
    // Paint only verified rows inside the native input, with the same metrics
    // as its text. A draft stops displaying the highlights once it diverges.
    const style = getComputedStyle(input);
    const height = Number.parseFloat(style.lineHeight);
    const padding = Number.parseFloat(style.paddingTop);
    const rows = [...verified].sort((a, b) => a - b);
    const stops: string[] = [];
    for (let index = 0; index < rows.length; index++) {
      const start = padding + (rows[index] - 1) * height;
      while (rows[index + 1] === rows[index] + 1) index++;
      const end = padding + rows[index] * height;
      stops.push(
        `transparent ${start}px`,
        `rgba(76, 139, 255, 0.19) ${start}px ${end}px`,
        `transparent ${end}px`,
      );
    }
    readBackground = `linear-gradient(to bottom, ${stops.join(", ")})`;
    input.style.backgroundRepeat = "no-repeat";
    input.style.backgroundSize = `100% ${padding + rows.at(-1)! * height}px`;
    const syncBackground = () => {
      input.style.backgroundPositionY = `${-input.scrollTop}px`;
    };
    input.addEventListener("scroll", syncBackground);
    input.scrollTop = Math.max(0, (rows[0] - 1) * height - input.clientHeight / 2);
    syncBackground();
  }
  renderStatus();
  return input;
}

/** Renders the right-hand VS Code-style Editor pane inside `parent`. */
export function renderExplorerEditor(parent: HTMLElement, filePath: string | undefined): void {
  const session_id = appState.getActiveSessionId();
  const key = fileKey(session_id, appState.getActiveWorkspaceDir(), filePath);
  if (view?.key === key) {
    if (view.editor.parentElement !== parent) parent.append(view.editor);
    return;
  }
  parent.querySelector(".editor-pane")?.remove();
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
  const openedPath = filePath;
  async function load() {
    const previousFocus = document.activeElement;
    function openBuffer(draft: ExplorerDraft, sessionId: string, verified = new Set<number>()) {
      const input = mountDraft(editor, key, openedPath, sessionId, draft, verified);
      if (editor.isConnected && document.activeElement === previousFocus) {
        input.focus({ preventScroll: true });
      }
    }
    const draft = drafts.get(key);
    if (draft && session_id) {
      openBuffer(draft, session_id);
      return;
    }
    editor.textContent = "Loading file...";
    try {
      const desktop = appState.getEffectiveHostKind() === "desktop";
      const file =
        desktop && session_id
          ? await readFile(request ?? { session_id, path: openedPath, ranges: [] })
          : undefined;
      const content =
        file?.text ?? extractFileContentFromSession(messagesState.getItems(), openedPath)?.content;
      if (content === undefined) throw new Error("No file preview available.");
      const lines = content.split(/\r?\n/);
      if (lines.length > 50000) throw new Error("File exceeds the 50,000-line preview limit.");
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
      const lineEnding = file?.revision ? editorLineEnding(content) : null;
      if (file?.revision && session_id && lineEnding) {
        const text = content.replace(/\r\n/g, "\n");
        openBuffer(
          {
            path: file.absolute_path,
            revision: file.revision,
            lineEnding,
            saved: text,
            text,
            saving: false,
            status: "",
          },
          session_id,
          highlight,
        );
        return;
      }
      const codeScroll = document.createElement("div");
      codeScroll.className = "editor-code-scroll";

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
      rightInfo.textContent = `${lang.toUpperCase()} · ${request || desktop ? "Read-only preview" : "Session preview"}`;
      statusBar.append(leftInfo, rightInfo);
      if (file?.revision && !lineEnding) {
        rightInfo.title = "Editing requires uniform LF or CRLF line endings";
      }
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
