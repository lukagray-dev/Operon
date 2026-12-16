/**
 * Review Full-File Diff Editor Renderer (`apps/ui/src/ts/right-sidebar/main-content/review/rev-editor/revEditor.ts`).
 *
 * Mirrors `explorer/exp-editor/expEditor.ts` (full-file code pane with syntax highlighting
 * and bottom status bar) while highlighting added (`+`, green) and removed (`-`, red) lines
 * inline with dual line-number gutters, matching Screenshot 2.
 */

import { resolveDevToolFileIcon } from "../../../../main-content/messages/asistant/work-group/tool-file-meta.js";
import { escapeHtml } from "../../../../main-content/messages/markdown/parser.js";
import { rightSidebarState } from "../../../state.js";
import type { ReviewDisplayModel } from "../types.js";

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

/** Renders the right-hand full-file green/red diff editor inside `parent`. */
export function renderRevEditor(parent: HTMLElement, model: ReviewDisplayModel): void {
  const editor = document.createElement("section");
  editor.className = "editor-pane rev-editor-pane";
  editor.setAttribute("aria-label", "Review Diff Editor");

  const file = model.selectedFile;
  if (!file) {
    const empty = document.createElement("div");
    empty.className = "editor-empty-state";
    empty.appendChild(createIcon("icon-right-sidebar-review"));
    const title = document.createElement("div");
    title.className = "editor-empty-title";
    title.textContent = model.viewerMessage ?? "No changes to review";
    const sub = document.createElement("div");
    sub.className = "editor-empty-subtitle";
    sub.textContent = "Edited files will appear in Changes on the left with full inline diffs.";
    if (model.viewerMessage) empty.append(title);
    else empty.append(title, sub);
    editor.appendChild(empty);
    parent.appendChild(editor);
    return;
  }

  // Compact File Header Bar (`[icon] filename  dir/path   +add -del`)
  const fileHeader = document.createElement("div");
  fileHeader.className = "rev-editor-file-header";

  const fileMeta = document.createElement("div");
  fileMeta.className = "rev-editor-file-meta";

  const iconSrc = resolveDevToolFileIcon(file.path);
  if (iconSrc) {
    const img = document.createElement("img");
    img.className = "explorer-tree-file-icon";
    img.src = iconSrc;
    img.alt = "";
    img.setAttribute("aria-hidden", "true");
    fileMeta.appendChild(img);
  } else {
    fileMeta.appendChild(createIcon("icon-right-sidebar-open-file"));
  }

  const nameEl = document.createElement("span");
  nameEl.className = "rev-editor-file-name";
  nameEl.textContent = file.fileName;
  fileMeta.appendChild(nameEl);

  if (file.dirPath) {
    const dirEl = document.createElement("span");
    dirEl.className = "rev-editor-file-dir";
    dirEl.textContent = file.dirPath;
    fileMeta.appendChild(dirEl);
  }

  fileHeader.appendChild(fileMeta);

  const rightHeader = document.createElement("div");
  rightHeader.className = "rev-editor-header-right";

  const statsEl = document.createElement("span");
  statsEl.className = "rev-editor-file-stats";
  const addSpan = document.createElement("span");
  addSpan.className = "rev-stat-add";
  addSpan.textContent = `+${file.insertions}`;
  const delSpan = document.createElement("span");
  delSpan.className = "rev-stat-del";
  delSpan.textContent = `-${file.deletions}`;
  statsEl.append(addSpan, delSpan);
  rightHeader.appendChild(statsEl);

  const openExplorerBtn = document.createElement("button");
  openExplorerBtn.type = "button";
  openExplorerBtn.className = "rev-editor-open-btn";
  openExplorerBtn.title = `Open ${file.fileName} in Explorer`;
  openExplorerBtn.setAttribute("aria-label", `Open ${file.fileName} in Explorer`);
  openExplorerBtn.appendChild(createIcon("icon-right-sidebar-code"));
  openExplorerBtn.addEventListener("click", () => {
    rightSidebarState.openTab({
      kind: "explorer",
      title: file.fileName,
      filePath: file.path,
    });
  });
  rightHeader.appendChild(openExplorerBtn);

  fileHeader.appendChild(rightHeader);
  editor.appendChild(fileHeader);

  // Full-File Dual-Gutter Syntax-Highlighted Diff Lines
  const codeScroll = document.createElement("div");
  codeScroll.className = "editor-code-scroll rev-editor-code-scroll";

  function appendNotice(message: string) {
    const note = document.createElement("div");
    note.className = "review-status-banner";
    note.textContent = message;
    codeScroll.append(note);
  }
  if (file.notice) appendNotice(file.notice);
  for (const [index, line] of file.lines.entries()) {
    const heading = file.headings?.get(index);
    if (heading) appendNotice(heading);
    const row = document.createElement("div");
    row.className = `editor-code-line rev-diff-line is-${line.type}`;

    const oldNumEl = document.createElement("span");
    oldNumEl.className = "rev-line-num is-old";
    oldNumEl.textContent = line.oldLineNum !== null ? String(line.oldLineNum) : "";

    const newNumEl = document.createElement("span");
    newNumEl.className = "rev-line-num is-new";
    newNumEl.textContent = line.newLineNum !== null ? String(line.newLineNum) : "";

    const signEl = document.createElement("span");
    signEl.className = "rev-line-sign";
    signEl.textContent = line.type === "add" ? "+" : line.type === "del" ? "-" : " ";

    const codeEl = document.createElement("span");
    codeEl.className = "editor-line-code rev-line-code";
    codeEl.innerHTML = highlightLineSafe(line.content, file.language);

    row.append(oldNumEl, newNumEl, signEl, codeEl);
    codeScroll.appendChild(row);
  }

  editor.appendChild(codeScroll);

  const statusBar = document.createElement("div");
  statusBar.className = "editor-status-bar";

  const leftStatus = document.createElement("span");
  // Review and Explorer share the same footer typography and truncation rules.
  leftStatus.className = "editor-status-item";
  leftStatus.textContent = `${file.path} · ${file.lines.length} lines`;

  const rightStatus = document.createElement("span");
  rightStatus.className = "editor-status-item";
  rightStatus.textContent = `${file.language.toUpperCase()} · ${
    model.scope === "agent_edits" ? "Agent Edits" : "Uncommitted"
  }`;

  statusBar.append(leftStatus, rightStatus);
  editor.appendChild(statusBar);

  parent.appendChild(editor);
}
