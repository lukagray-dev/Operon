/**
 * Specialized Tool Card Renderers for Operon's WorkGroup Timeline
 * (`apps/ui/src/ts/main-content/messages/asistant/work-group/tool-card-renderers.ts`).
 *
 * Aligns 100% with `docs/TOOLS-AND-RESEARCH.md` schemas (`read_files`, `write_file`,
 * `edit_file`, `list_dir`, `glob_search`, `grep_search`, `run_command`, `web_search`,
 * `web_fetch`, `memory_*`, `subagent`, `browser_*`) in strict Monochrome + Liquid Glass.
 */

import { getRpc } from "../../../../shared/rpc.js";
import type { SessionGetResult, TodoItem, TodoStatus } from "../../../../shared/types.js";
import { copyTextToClipboard } from "../../markdown/markdown.js";
import { escapeHtml } from "../../markdown/parser.js";
import {
  computeAppendDiff,
  computeDiffBetweenTexts,
  computeWriteDiff,
  detectLanguageFromPath,
  type DiffHunk,
  type DiffResult,
} from "./diff-utils.js";
import {
  bindCardScrollChaining,
  createCardStatusBadge,
  createDiffViewerElement,
} from "./diff-viewer.js";
import { resolveDevToolFileIcon } from "./tool-file-meta.js";
import type { WorkGroupToolItem, WorkGroupToolStatus } from "./types.js";

function parseJsonSafe(raw: unknown): Record<string, unknown> {
  if (!raw) return {};
  if (typeof raw === "object" && !Array.isArray(raw)) {
    return raw as Record<string, unknown>;
  }
  if (typeof raw !== "string") return {};
  try {
    let parsed: unknown = JSON.parse(raw);
    while (typeof parsed === "string") {
      parsed = JSON.parse(parsed);
    }
    if (typeof parsed === "object" && parsed !== null && !Array.isArray(parsed)) {
      return parsed as Record<string, unknown>;
    }
  } catch {
    // Non-JSON payload; return empty object cleanly.
  }
  return {};
}

function highlightCodeLineSafe(lineContent: string, lang: string): string {
  if (!lineContent || lineContent.trim().length === 0) {
    return "&nbsp;";
  }
  const hljs = typeof window !== "undefined" ? window.hljs : undefined;
  if (hljs && lang && lang !== "text") {
    try {
      const res = hljs.highlight(lineContent, { language: lang, ignoreIllegals: true });
      return res.value || escapeHtml(lineContent);
    } catch {
      // Fallback to escaped text.
    }
  }
  return escapeHtml(lineContent);
}

function createCopyButton(getText: () => string, tooltip: string): HTMLButtonElement {
  const copyBtn = document.createElement("button");
  copyBtn.className = "diff-copy-btn";
  copyBtn.type = "button";
  copyBtn.setAttribute("aria-label", tooltip);
  copyBtn.setAttribute("data-tooltip", tooltip);

  const icon = document.createElement("span");
  icon.className = "ui-icon icon-diff-copy";
  icon.setAttribute("aria-hidden", "true");
  copyBtn.appendChild(icon);

  copyBtn.addEventListener("click", (e) => {
    e.stopPropagation();
    void copyTextToClipboard(getText()).then((copied) => {
      if (!copied) return;
      copyBtn.classList.add("copied");
      icon.className = "ui-icon icon-diff-check";
      window.setTimeout(() => {
        copyBtn.classList.remove("copied");
        icon.className = "ui-icon icon-diff-copy";
      }, 1800);
    });
  });
  return copyBtn;
}

function createCardHeader(
  leftNode: HTMLElement,
  status: WorkGroupToolStatus,
  getCopyText: () => string,
  copyTooltip: string,
): HTMLElement {
  const header = document.createElement("div");
  header.className = "tool-custom-header";
  header.appendChild(leftNode);

  const rightGroup = document.createElement("div");
  rightGroup.className = "tool-header-right";
  rightGroup.appendChild(createCardStatusBadge(status));
  rightGroup.appendChild(createCopyButton(getCopyText, copyTooltip));
  header.appendChild(rightGroup);
  return header;
}

function buildPathLabel(rawPath: string): HTMLElement {
  const pathParts = rawPath.split(/[/\\]/);
  const baseName = pathParts.pop() || rawPath;
  const dirPrefix = pathParts.join("/");

  const label = document.createElement("div");
  label.className = "diff-path-label";
  label.setAttribute("data-tooltip", rawPath);

  if (dirPrefix) {
    const dirSpan = document.createElement("span");
    dirSpan.className = "diff-dir-prefix";
    dirSpan.textContent = `${dirPrefix}/`;
    label.appendChild(dirSpan);
  }
  const baseSpan = document.createElement("span");
  baseSpan.className = "diff-base-name";
  baseSpan.textContent = baseName;
  label.appendChild(baseSpan);
  return label;
}

/** Extracts single- or multi-operation file modifications into unified DiffViewer cards. */
export function renderFileModificationCard(item: WorkGroupToolItem): HTMLElement {
  const name = item.tool_name.toLowerCase();
  const args = parseJsonSafe(item.tool_args);
  const ops = Array.isArray(args.operations)
    ? (args.operations as Array<Record<string, unknown>>)
    : null;

  if (ops && ops.length > 0) {
    if (ops.length === 1) {
      return renderSingleModOp(name, ops[0], item.tool_status, item.tool_result);
    }
    const stack = document.createElement("div");
    stack.className = "tool-batch-stack";
    for (const op of ops) {
      stack.appendChild(renderSingleModOp(name, op, item.tool_status, ""));
    }
    return stack;
  }

  return renderSingleModOp(name, args, item.tool_status, item.tool_result);
}

function renderSingleModOp(
  toolName: string,
  op: Record<string, unknown>,
  status: WorkGroupToolStatus,
  rawResult: string,
): HTMLElement {
  const rawPath = String(op.path ?? op.file ?? op.file_path ?? "file");
  const mode =
    typeof op.mode === "string"
      ? op.mode.toLowerCase()
      : op.append === true
        ? "append"
        : op.overwrite === true
          ? "overwrite"
          : "";

  if (
    toolName.includes("write") &&
    (mode === "create" || mode === "overwrite" || typeof op.content === "string")
  ) {
    const text = typeof op.content === "string" ? op.content : "";
    const diffResult = mode === "append" ? computeAppendDiff(text) : computeWriteDiff(text);
    return createDiffViewerElement({
      filePath: rawPath,
      action: mode === "append" ? "APPEND" : "WRITE",
      diffResult,
      toolStatus: status,
      resultMessage:
        status === "completed" ? rawResult.split("\n")[0] || "File written" : rawResult,
      rawCodeToCopy: text,
    });
  }

  if (Array.isArray(op.edits) && op.edits.length > 0) {
    const combinedHunks: DiffHunk[] = [];
    let insertions = 0;
    let deletions = 0;
    (op.edits as Array<Record<string, unknown>>).forEach((h, idx) => {
      const oldStr = String(h.old_string ?? h.old ?? "");
      const newStr = String(h.new_string ?? h.new ?? "");
      const diff = computeDiffBetweenTexts(oldStr, newStr, (idx + 1) * 10);
      combinedHunks.push(...diff.hunks);
      insertions += diff.stats.insertions;
      deletions += diff.stats.deletions;
    });
    const diffResult: DiffResult = {
      hunks: combinedHunks,
      stats: { insertions, deletions },
    };
    return createDiffViewerElement({
      filePath: rawPath,
      action: "EDIT",
      diffResult,
      toolStatus: status,
      resultMessage:
        status === "completed"
          ? "Edit hunks applied"
          : status === "failed"
            ? rawResult.split("\n")[0] || "Edit failed"
            : "Applying edits...",
    });
  }

  const oldStr = typeof op.old_string === "string" ? op.old_string : "";
  const newStr = typeof op.new_string === "string" ? op.new_string : "";
  const diffResult = computeDiffBetweenTexts(oldStr, newStr);
  return createDiffViewerElement({
    filePath: rawPath,
    action: "EDIT",
    diffResult,
    toolStatus: status,
    resultMessage: status === "failed" ? rawResult : undefined,
  });
}

/** Renders `read_files` / `memory_read` payloads with sticky line numbers and syntax highlighting. */
export function renderFileReadCard(item: WorkGroupToolItem): HTMLElement {
  const args = parseJsonSafe(item.tool_args);
  const pathsArr = Array.isArray(args.paths) ? (args.paths as string[]) : [];
  const rawPath = String(pathsArr[0] ?? args.path ?? args.file ?? "file").replace(
    /#\d+-(?:\d+|EOF)$/i,
    "",
  );
  const lang = detectLanguageFromPath(rawPath);

  const rawContent = item.tool_result || "";
  const card = document.createElement("div");
  card.className = `tool-custom-card tool-read-card status-${item.tool_status}`;

  const leftGroup = document.createElement("div");
  leftGroup.className = "tool-header-left";
  const fileIconSrc = resolveDevToolFileIcon(rawPath);
  if (fileIconSrc) {
    const iconImg = document.createElement("img");
    iconImg.className = "tool-card-file-icon";
    iconImg.src = fileIconSrc;
    iconImg.alt = "";
    iconImg.setAttribute("aria-hidden", "true");
    leftGroup.appendChild(iconImg);
  }
  leftGroup.appendChild(buildPathLabel(rawPath));
  card.appendChild(
    createCardHeader(leftGroup, item.tool_status, () => rawContent, "Copy file content"),
  );

  const viewport = document.createElement("div");
  viewport.className = "tool-read-viewport";
  bindCardScrollChaining(viewport);
  const linesContainer = document.createElement("div");
  linesContainer.className = "tool-read-lines-container";

  if (!rawContent.trim()) {
    const emptyEl = document.createElement("div");
    emptyEl.className = "diff-empty-notice";
    emptyEl.textContent =
      item.tool_status === "running" ? "Reading file content..." : "(Empty file)";
    linesContainer.appendChild(emptyEl);
  } else {
    const lines = rawContent.split(/\r?\n/);
    // Strip our `=== ... | Line N to M ===` header and `L<n>: ` prefixes so the
    // sticky line gutter displays exact file line numbers without duplicating them.
    let startLineNum =
      typeof args.start_line === "number" && args.start_line >= 1 ? args.start_line : 1;
    let contentLines = lines;
    const headerMatch = lines[0]?.match(/^=== .+ \| Line (\d+) to /);
    if (headerMatch) {
      startLineNum = Number(headerMatch[1]) || startLineNum;
      contentLines = lines.slice(1);
    }
    contentLines.forEach((rawLine, idx) => {
      const prefixMatch = rawLine.match(/^L(\d+): (.*)$/);
      const displayNum = prefixMatch ? prefixMatch[1] : String(startLineNum + idx);
      const lineText = prefixMatch ? prefixMatch[2] : rawLine;

      const lineRow = document.createElement("div");
      lineRow.className = "tool-read-line-row";

      const numSpan = document.createElement("span");
      numSpan.className = "tool-read-gutter-num";
      numSpan.textContent = displayNum;
      lineRow.appendChild(numSpan);

      const codeSpan = document.createElement("span");
      codeSpan.className = "tool-read-code-text";
      codeSpan.innerHTML = highlightCodeLineSafe(lineText, lang);
      lineRow.appendChild(codeSpan);

      linesContainer.appendChild(lineRow);
    });
  }

  viewport.appendChild(linesContainer);
  card.appendChild(viewport);
  return card;
}

/** Renders `run_command` shell execution card (`$ command` + stdout/stderr). */
export function renderCommandCard(item: WorkGroupToolItem): HTMLElement {
  const args = parseJsonSafe(item.tool_args);
  const command = String(args.command ?? args.CommandLine ?? args.cmd ?? "");
  const cwd = String(args.cwd ?? args.dir ?? "");

  const card = document.createElement("div");
  card.className = `tool-custom-card tool-cmd-card status-${item.tool_status}`;

  const leftGroup = document.createElement("div");
  leftGroup.className = "tool-header-left";

  const promptSpan = document.createElement("span");
  promptSpan.className = "tool-cmd-prompt";
  promptSpan.textContent = "$";
  leftGroup.appendChild(promptSpan);

  const cmdSpan = document.createElement("span");
  cmdSpan.className = "tool-cmd-string";
  cmdSpan.textContent = command || "Command";
  if (command) {
    cmdSpan.setAttribute("data-tooltip", command);
  }
  leftGroup.appendChild(cmdSpan);

  if (cwd) {
    const cwdChip = document.createElement("span");
    cwdChip.className = "tool-cwd-chip";
    cwdChip.textContent = cwd.split(/[/\\]/).pop() || cwd;
    cwdChip.setAttribute("data-tooltip", cwd);
    leftGroup.appendChild(cwdChip);
  }

  card.appendChild(
    createCardHeader(
      leftGroup,
      item.tool_status,
      () => `$ ${command}\n${item.tool_result || ""}`,
      "Copy command & output",
    ),
  );

  const termBody = document.createElement("div");
  termBody.className = "tool-terminal-body";
  bindCardScrollChaining(termBody);
  const pre = document.createElement("pre");
  pre.className = "tool-terminal-pre";
  const code = document.createElement("code");
  code.textContent =
    item.tool_result || (item.tool_status === "running" ? "Executing command..." : "(no output)");
  pre.appendChild(code);
  termBody.appendChild(pre);
  card.appendChild(termBody);
  return card;
}

/** Renders `grep_search`, `glob_search`, `list_dir`, `memory_search`, and `memory_list`. */
export function renderSearchCard(item: WorkGroupToolItem): HTMLElement {
  const args = parseJsonSafe(item.tool_args);
  const query = String(args.pattern ?? args.query ?? args.path ?? item.tool_name);
  const searchPaths = Array.isArray(args.paths)
    ? (args.paths as string[]).join(", ")
    : String(args.path ?? "");

  const card = document.createElement("div");
  card.className = `tool-custom-card tool-search-card status-${item.tool_status}`;

  const leftGroup = document.createElement("div");
  leftGroup.className = "tool-header-left";

  const querySpan = document.createElement("span");
  querySpan.className = "tool-search-query";
  querySpan.textContent = query;
  leftGroup.appendChild(querySpan);

  if (searchPaths && searchPaths !== query) {
    const pathSpan = document.createElement("span");
    pathSpan.className = "tool-search-path";
    pathSpan.textContent = searchPaths;
    leftGroup.appendChild(pathSpan);
  }

  card.appendChild(
    createCardHeader(leftGroup, item.tool_status, () => item.tool_result || "", "Copy results"),
  );

  const body = document.createElement("div");
  body.className = "tool-search-body";
  bindCardScrollChaining(body);
  const pre = document.createElement("pre");
  pre.className = "tool-search-pre";
  const code = document.createElement("code");
  code.textContent =
    item.tool_result || (item.tool_status === "running" ? "Searching..." : "(no results)");
  pre.appendChild(code);
  body.appendChild(pre);
  card.appendChild(body);
  return card;
}

/** Renders `web_search` and `web_fetch` grounded research cards. */
export function renderWebCard(item: WorkGroupToolItem): HTMLElement {
  const args = parseJsonSafe(item.tool_args);
  const target = String(args.url ?? args.query ?? item.tool_name);

  const card = document.createElement("div");
  card.className = `tool-custom-card tool-web-card status-${item.tool_status}`;

  const leftGroup = document.createElement("div");
  leftGroup.className = "tool-header-left";

  const urlSpan = document.createElement("span");
  urlSpan.className = "tool-web-url";
  urlSpan.textContent = target;
  urlSpan.setAttribute("data-tooltip", target);
  leftGroup.appendChild(urlSpan);

  card.appendChild(
    createCardHeader(leftGroup, item.tool_status, () => item.tool_result || "", "Copy output"),
  );

  const body = document.createElement("div");
  body.className = "tool-search-body";
  bindCardScrollChaining(body);
  const pre = document.createElement("pre");
  pre.className = "tool-search-pre";
  const code = document.createElement("code");
  code.textContent =
    item.tool_result ||
    (item.tool_status === "running" ? "Fetching web content..." : "(no content)");
  pre.appendChild(code);
  body.appendChild(pre);
  card.appendChild(body);
  return card;
}

/**
 * Renders a `subagent` delegation card that loads the child `sub_<ULID>.json`
 * execution transcript on demand via `session.get`.
 */
export function renderSubagentCard(item: WorkGroupToolItem): HTMLElement {
  const args = parseJsonSafe(item.tool_args);
  const title = String(args.title ?? "Delegated Subagent");
  const task = String(args.task ?? "");

  const card = document.createElement("div");
  card.className = `tool-custom-card tool-subagent-card status-${item.tool_status}`;

  const leftGroup = document.createElement("div");
  leftGroup.className = "tool-header-left";

  const badge = document.createElement("span");
  badge.className = "tool-arg-chip";
  badge.textContent = item.subagent_session_id ?? "subagent";
  leftGroup.appendChild(badge);

  const titleSpan = document.createElement("span");
  titleSpan.className = "tool-generic-name";
  titleSpan.textContent = title;
  leftGroup.appendChild(titleSpan);

  card.appendChild(
    createCardHeader(leftGroup, item.tool_status, () => item.tool_result || task, "Copy trace"),
  );

  const body = document.createElement("div");
  body.className = "tool-generic-body";
  bindCardScrollChaining(body);

  if (task) {
    const taskDiv = document.createElement("div");
    taskDiv.className = "tool-subagent-task";
    taskDiv.textContent = task;
    body.appendChild(taskDiv);
  }

  const traceBox = document.createElement("pre");
  traceBox.className = "tool-generic-pre";
  const traceCode = document.createElement("code");
  traceCode.textContent =
    item.tool_result || (item.tool_status === "running" ? "Subagent executing..." : "(completed)");
  traceBox.appendChild(traceCode);
  body.appendChild(traceBox);

  if (item.subagent_session_id) {
    const inspectBtn = document.createElement("button");
    inspectBtn.type = "button";
    inspectBtn.className = "tool-subagent-inspect-btn";
    inspectBtn.textContent = "Inspect Subagent Trace";
    inspectBtn.addEventListener("click", (e) => {
      e.stopPropagation();
      inspectBtn.disabled = true;
      inspectBtn.textContent = "Loading trace...";
      void getRpc()
        .call<SessionGetResult>("session.get", { session_id: item.subagent_session_id })
        .then((res) => {
          const lines = res.session.messages
            .filter((m) => m.kind !== "turn_timestamp")
            .map((m) => {
              const summary = m.content
                .map((b) => {
                  if (b.type === "text") return b.text;
                  if (b.type === "thinking") return `[thinking] ${b.text}`;
                  if (b.type === "tool_use") return `[tool] ${b.name}(${JSON.stringify(b.input)})`;
                  if (b.type === "tool_result") return b.content;
                  return "";
                })
                .filter(Boolean)
                .join("\n");
              return `${m.role.toUpperCase()}: ${summary}`;
            })
            .join("\n\n");
          traceCode.textContent = lines || "(empty subagent trace)";
          inspectBtn.remove();
        })
        .catch((err) => {
          inspectBtn.disabled = false;
          inspectBtn.textContent = "Retry Trace";
          console.warn("[SubagentCard] Failed to load trace:", err);
        });
    });
    body.appendChild(inspectBtn);
  }

  card.appendChild(body);
  return card;
}

/** Parses the canonical `format_todos` raw-text banner into structured `TodoItem` rows. */
export function parseTodoBannerItems(rawResult: string): TodoItem[] {
  if (!rawResult) return [];
  const items: TodoItem[] = [];
  const lineRe = /^\[([ x~])\]\s+([^:]+):\s+(.*?)(?:\s+\((pending|in_progress|completed)\))?\s*$/;
  for (const line of rawResult.split(/\r?\n/)) {
    const match = lineRe.exec(line.trim());
    if (!match) continue;
    const [, marker, id, content, label] = match;
    const status: TodoStatus =
      label === "completed" || marker === "x"
        ? "completed"
        : label === "in_progress" || marker === "~"
          ? "in_progress"
          : "pending";
    items.push({ id: id.trim(), content: content.trim(), status });
  }
  return items;
}

/** Builds a clean monochrome status indicator matching the minimal checklist UI. */
export function createTodoStatusIndicator(status: TodoStatus): HTMLSpanElement {
  const indicator = document.createElement("span");
  indicator.className = `todo-status-indicator status-${status}`;
  indicator.setAttribute("aria-hidden", "true");
  return indicator;
}

/** Minimalist inline checklist card for `todo_create`, `todo_update`, and `todo_list`. */
export function renderTodoCard(item: WorkGroupToolItem): HTMLElement {
  const parsed = parseTodoBannerItems(item.tool_result);
  let rows = parsed;
  if (rows.length === 0 && item.tool_name.toLowerCase() === "todo_create") {
    const args = parseJsonSafe(item.tool_args);
    if (Array.isArray(args.items)) {
      rows = args.items.map((text, idx) => ({
        id: `todo_${String(idx + 1).padStart(2, "0")}`,
        content: String(text),
        status: "pending" as const,
      }));
    }
  }

  const card = document.createElement("div");
  card.className = `tool-custom-card todo-checklist-card status-${item.tool_status}`;

  if (rows.length === 0) {
    const empty = document.createElement("div");
    empty.className = "todo-checklist-empty";
    empty.textContent =
      item.tool_status === "running"
        ? "Updating checklist..."
        : item.tool_result || "Checklist is empty.";
    card.appendChild(empty);
    return card;
  }

  const list = document.createElement("ul");
  list.className = "todo-checklist";
  list.setAttribute("role", "list");
  for (const todo of rows) {
    const li = document.createElement("li");
    li.className = `todo-item-row status-${todo.status}`;
    li.appendChild(createTodoStatusIndicator(todo.status));
    const label = document.createElement("span");
    label.className = "todo-item-text";
    label.textContent = todo.content;
    li.appendChild(label);
    list.appendChild(li);
  }
  card.appendChild(list);
  return card;
}

/** Fallback card for `browser_*`, MCP, or miscellaneous tools. */
export function renderGenericToolCard(item: WorkGroupToolItem): HTMLElement {
  const args = parseJsonSafe(item.tool_args);
  const card = document.createElement("div");
  card.className = `tool-custom-card tool-generic-card status-${item.tool_status}`;

  const leftGroup = document.createElement("div");
  leftGroup.className = "tool-header-left";
  const chipsContainer = document.createElement("div");
  chipsContainer.className = "tool-args-chips-container";

  const entries = Object.entries(args);
  if (entries.length > 0) {
    for (const [key, val] of entries.slice(0, 4)) {
      const chip = document.createElement("span");
      chip.className = "tool-arg-chip";
      const valStr = typeof val === "object" ? JSON.stringify(val) : String(val);
      chip.textContent = `${key}: ${valStr}`;
      chipsContainer.appendChild(chip);
    }
  } else {
    const chip = document.createElement("span");
    chip.className = "tool-arg-chip";
    chip.textContent = item.tool_name;
    chipsContainer.appendChild(chip);
  }
  leftGroup.appendChild(chipsContainer);

  card.appendChild(
    createCardHeader(leftGroup, item.tool_status, () => item.tool_result || "", "Copy output"),
  );

  const genericBody = document.createElement("div");
  genericBody.className = "tool-generic-body";
  bindCardScrollChaining(genericBody);
  const pre = document.createElement("pre");
  pre.className = "tool-generic-pre";
  const code = document.createElement("code");
  code.textContent =
    item.tool_result || (item.tool_status === "running" ? "Tool executing..." : "(no output)");
  pre.appendChild(code);
  genericBody.appendChild(pre);
  card.appendChild(genericBody);
  return card;
}
