/**
 * Unified Diff Viewer Card Component
 * (`apps/ui/src/ts/main-content/messages/asistant/work-group/diff-viewer.ts`).
 *
 * Strictly enforces Operon's design decision: ONLY `+` added lines and `-` removed
 * lines carry green/red diff tints; all surrounding card chrome, headers, status
 * icons, and controls remain pure Monochrome + Liquid Glass.
 */

import { copyTextToClipboard } from "../../markdown/markdown.js";
import { escapeHtml } from "../../markdown/parser.js";
import { detectLanguageFromPath, type DiffHunk, type DiffLine, type DiffResult } from "./diff-utils.js";
import { resolveDevToolFileIcon, shouldChainWheelToConversation } from "./tool-file-meta.js";
import type { WorkGroupToolStatus } from "./types.js";

export interface DiffViewerOptions {
  filePath: string;
  action: "EDIT" | "WRITE" | "APPEND" | "DELETE";
  diffResult: DiffResult;
  toolStatus: WorkGroupToolStatus;
  resultMessage?: string;
  failures?: Array<{ hunk_index?: number; old_string?: string; reason: string }>;
  rawCodeToCopy?: string;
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

function renderDiffLineElement(line: DiffLine, lang: string): HTMLElement {
  const row = document.createElement("div");
  const typeClass =
    line.type === "add"
      ? "diff-line-add"
      : line.type === "del"
        ? "diff-line-del"
        : "diff-line-ctx";
  row.className = `diff-line-row ${typeClass}`;

  const gutter = document.createElement("div");
  gutter.className = "diff-line-gutter";

  const oldGutter = document.createElement("span");
  oldGutter.className = "diff-gutter-num old-num";
  oldGutter.textContent = line.oldLineNum !== undefined ? String(line.oldLineNum) : "";
  gutter.appendChild(oldGutter);

  const newGutter = document.createElement("span");
  newGutter.className = "diff-gutter-num new-num";
  newGutter.textContent = line.newLineNum !== undefined ? String(line.newLineNum) : "";
  gutter.appendChild(newGutter);

  const marker = document.createElement("span");
  marker.className = "diff-marker";
  marker.textContent = line.type === "add" ? "+" : line.type === "del" ? "-" : " ";
  gutter.appendChild(marker);

  row.appendChild(gutter);

  const codeEl = document.createElement("span");
  codeEl.className = "diff-code-text";
  codeEl.innerHTML = highlightLineSafe(line.content, lang);
  row.appendChild(codeEl);

  return row;
}

function renderHunkElement(hunk: DiffHunk, lang: string): HTMLElement {
  const hunkBox = document.createElement("div");
  hunkBox.className = "diff-hunk-box";

  if (!hunk.lines || hunk.lines.length === 0) {
    const emptyNotice = document.createElement("div");
    emptyNotice.className = "diff-empty-notice";
    emptyNotice.textContent = "(Empty file or no content)";
    hunkBox.appendChild(emptyNotice);
  } else {
    for (const line of hunk.lines) {
      hunkBox.appendChild(renderDiffLineElement(line, lang));
    }
  }
  return hunkBox;
}

/** Builds a monochrome status badge icon for diff/tool card headers. */
export function createCardStatusBadge(status: WorkGroupToolStatus): HTMLElement {
  const badge = document.createElement("span");
  badge.className = `tool-status-badge status-${status}`;

  const icon = document.createElement("span");
  icon.setAttribute("aria-hidden", "true");
  if (status === "completed") {
    badge.setAttribute("data-tooltip", "Completed");
    icon.className = "ui-icon icon-tool-status-check";
  } else if (status === "failed") {
    badge.setAttribute("data-tooltip", "Failed");
    icon.className = "ui-icon icon-tool-status-failed";
  } else {
    badge.setAttribute("data-tooltip", "Running...");
    icon.className = "ui-icon icon-tool-status-running";
  }
  badge.appendChild(icon);
  return badge;
}

function findVerticallyScrollableAncestor(startEl: HTMLElement | null): HTMLElement | null {
  let cursor = startEl;
  while (cursor && cursor !== document.documentElement) {
    const style = window.getComputedStyle(cursor);
    const overflowY = style.overflowY;
    if (
      (overflowY === "auto" || overflowY === "scroll" || cursor.id === "main-messages-area") &&
      cursor.scrollHeight > cursor.clientHeight + 1
    ) {
      return cursor;
    }
    cursor = cursor.parentElement;
  }
  return document.getElementById("main-messages-area");
}

/**
 * Attaches smart wheel chaining to a scrollable tool card body so vertical mouse wheel
 * input scrolls the outer conversation whenever the card has no vertical overflow (or hits
 * its top/bottom limit), rather than trapping the scroll cursor inside the card.
 */
export function bindCardScrollChaining(scrollViewport: HTMLElement): void {
  scrollViewport.addEventListener(
    "wheel",
    (event: WheelEvent) => {
      const chain = shouldChainWheelToConversation({
        scrollTop: scrollViewport.scrollTop,
        scrollHeight: scrollViewport.scrollHeight,
        clientHeight: scrollViewport.clientHeight,
        deltaY: event.deltaY,
        deltaX: event.deltaX,
      });
      if (!chain) {
        return;
      }

      const conversation = findVerticallyScrollableAncestor(scrollViewport.parentElement);
      if (!conversation) {
        return;
      }

      event.preventDefault();
      const pixelDeltaY =
        event.deltaMode === WheelEvent.DOM_DELTA_LINE
          ? event.deltaY * 16
          : event.deltaMode === WheelEvent.DOM_DELTA_PAGE
            ? event.deltaY * conversation.clientHeight
            : event.deltaY;
      conversation.scrollTop += pixelDeltaY;
    },
    { passive: false },
  );
}

/** Creates a GitHub-style unified diff viewer card. */
export function createDiffViewerElement(options: DiffViewerOptions): HTMLElement {
  const { filePath, diffResult, toolStatus, resultMessage, failures, rawCodeToCopy } = options;
  const lang = detectLanguageFromPath(filePath);

  const container = document.createElement("div");
  container.className = `diff-viewer-card status-${toolStatus}`;

  const header = document.createElement("div");
  header.className = "diff-viewer-header";

  const leftGroup = document.createElement("div");
  leftGroup.className = "diff-header-left";

  const pathParts = filePath.split(/[/\\]/);
  const baseName = pathParts.pop() || filePath;
  const dirPrefix = pathParts.join("/");

  const fileIconSrc = resolveDevToolFileIcon(filePath);
  if (fileIconSrc) {
    const iconImg = document.createElement("img");
    iconImg.className = "tool-card-file-icon";
    iconImg.src = fileIconSrc;
    iconImg.alt = "";
    iconImg.setAttribute("aria-hidden", "true");
    leftGroup.appendChild(iconImg);
  }

  const pathLabel = document.createElement("div");
  pathLabel.className = "diff-path-label";
  pathLabel.setAttribute("data-tooltip", filePath);

  if (dirPrefix) {
    const dirSpan = document.createElement("span");
    dirSpan.className = "diff-dir-prefix";
    dirSpan.textContent = `${dirPrefix}/`;
    pathLabel.appendChild(dirSpan);
  }

  const baseSpan = document.createElement("span");
  baseSpan.className = "diff-base-name";
  baseSpan.textContent = baseName;
  pathLabel.appendChild(baseSpan);
  leftGroup.appendChild(pathLabel);

  const { insertions, deletions } = diffResult.stats;
  if (insertions > 0 || deletions > 0) {
    const statsGroup = document.createElement("div");
    statsGroup.className = "diff-stats-text-group";

    const addSpan = document.createElement("span");
    addSpan.className = "stat-add-text";
    addSpan.textContent = `+${insertions}`;
    statsGroup.appendChild(addSpan);

    const delSpan = document.createElement("span");
    delSpan.className = "stat-del-text";
    delSpan.textContent = `-${deletions}`;
    statsGroup.appendChild(delSpan);

    leftGroup.appendChild(statsGroup);
  }
  header.appendChild(leftGroup);

  const rightGroup = document.createElement("div");
  rightGroup.className = "diff-header-right";
  rightGroup.appendChild(createCardStatusBadge(toolStatus));

  const copyBtn = document.createElement("button");
  copyBtn.className = "diff-copy-btn";
  copyBtn.type = "button";
  copyBtn.setAttribute("aria-label", "Copy diff text");
  copyBtn.setAttribute("data-tooltip", "Copy diff text");

  const copyIcon = document.createElement("span");
  copyIcon.className = "ui-icon icon-diff-copy";
  copyIcon.setAttribute("aria-hidden", "true");
  copyBtn.appendChild(copyIcon);

  copyBtn.addEventListener("click", (e) => {
    e.stopPropagation();
    const textToCopy =
      rawCodeToCopy ??
      diffResult.hunks
        .map(
          (h) =>
            `${h.header}\n${h.lines
              .map((l) => `${l.type === "add" ? "+" : l.type === "del" ? "-" : " "}${l.content}`)
              .join("\n")}`,
        )
        .join("\n\n");

    void copyTextToClipboard(textToCopy).then((copied) => {
      if (!copied) return;
      copyBtn.classList.add("copied");
      copyIcon.className = "ui-icon icon-diff-check";
      window.setTimeout(() => {
        copyBtn.classList.remove("copied");
        copyIcon.className = "ui-icon icon-diff-copy";
      }, 1800);
    });
  });

  rightGroup.appendChild(copyBtn);
  header.appendChild(rightGroup);
  container.appendChild(header);

  const body = document.createElement("div");
  body.className = "diff-viewer-body";
  bindCardScrollChaining(body);

  const hasAnyLines =
    diffResult.hunks && diffResult.hunks.some((h) => Array.isArray(h.lines) && h.lines.length > 0);
  if (!hasAnyLines) {
    const emptyNotice = document.createElement("div");
    emptyNotice.className = "diff-empty-notice";
    emptyNotice.textContent =
      toolStatus === "running" ? "Generating diff changes..." : "No text changes to display";
    body.appendChild(emptyNotice);
  } else {
    for (const hunk of diffResult.hunks) {
      body.appendChild(renderHunkElement(hunk, lang));
    }
  }
  container.appendChild(body);

  if (failures && failures.length > 0) {
    const failureBox = document.createElement("div");
    failureBox.className = "diff-failure-box";
    for (const f of failures) {
      const item = document.createElement("div");
      item.className = "diff-failure-item";
      const reasonEl = document.createElement("span");
      reasonEl.className = "diff-failure-reason";
      reasonEl.textContent = f.reason || "Hunk failed to match";
      item.appendChild(reasonEl);
      failureBox.appendChild(item);
    }
    container.appendChild(failureBox);
  } else if (resultMessage && resultMessage.trim().length > 0) {
    const footer = document.createElement("div");
    footer.className = `diff-viewer-footer ${toolStatus === "failed" ? "failed" : "success"}`;
    footer.textContent = resultMessage;
    container.appendChild(footer);
  }

  return container;
}
