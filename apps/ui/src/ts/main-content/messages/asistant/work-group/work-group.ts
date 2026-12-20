/**
 * Assistant WorkGroup & Tool Execution Timeline DOM Renderer
 * (`apps/ui/src/ts/main-content/messages/asistant/work-group/work-group.ts`).
 *
 * Renders:
 * - Active Thinking Orb (`ThinkingOrbRenderer`) + `Working... Ns` header
 * - Settled summary header (`Thought · N tool calls · Worked for Ns`)
 * - 1px vertical timeline spine with monochrome 14px SVG checkpoint icons
 * - Expandable specialized tool cards in-place without destroying scroll or animations.
 */

import { fileActivities, type FileActivity } from "./file-activity.js";
import { appState } from "../../../../shared/state.js";
import { liveMarkdownRenderer, renderMarkdownIntoElement } from "../../markdown/markdown.js";
import { ThinkingOrbRenderer } from "../thinking-orbs/orb-renderer.js";
import {
  renderCommandCard,
  renderFileModificationCard,
  renderFileReadCard,
  renderGenericToolCard,
  renderSearchCard,
  renderSubagentCard,
  renderTodoCard,
  renderWebCard,
} from "./tool-card-renderers.js";
import { buildToolHeaderPresentation } from "./tool-file-meta.js";
import type { WorkGroupData, WorkGroupItem, WorkGroupToolItem } from "./types.js";

export function isListTool(name: string): boolean {
  const n = name.toLowerCase();
  return n === "list_dir" || n === "memory_list" || n === "ls";
}

export function isReadTool(name: string): boolean {
  const n = name.toLowerCase();
  return n === "read_files" || n === "read_file" || n === "memory_read" || n === "view_media";
}

export function isEditTool(name: string): boolean {
  const n = name.toLowerCase();
  return (
    n === "write_file" ||
    n === "edit_file" ||
    n === "memory_write" ||
    n === "memory_edit" ||
    n === "memory_delete"
  );
}

export function isSearchTool(name: string): boolean {
  const n = name.toLowerCase();
  return n === "grep_search" || n === "glob_search" || n === "memory_search";
}

export function isTodoTool(name: string): boolean {
  const n = name.toLowerCase();
  return n === "todo_create" || n === "todo_update" || n === "todo_list";
}

export function isWebTool(name: string): boolean {
  const n = name.toLowerCase();
  return (
    n === "web_search" ||
    n === "web_fetch" ||
    n === "browser_tabs" ||
    n === "browser_navigate" ||
    n === "browser_snapshot"
  );
}

export function getItemIconClass(name: string): string {
  const n = name.toLowerCase();
  if (n === "subagent") return "icon-tool-subagent";
  if (isListTool(n)) return "icon-tool-list";
  if (isReadTool(n)) return "icon-tool-read";
  if (isEditTool(n)) return "icon-tool-edit";
  if (isSearchTool(n)) return "icon-tool-search";
  if (isTodoTool(n)) return "icon-tool-list";
  if (isWebTool(n)) return "icon-tool-web";
  return "icon-tool-general";
}

function parseArgsObject(argsJson: string): Record<string, unknown> {
  if (!argsJson) return {};
  try {
    const parsed = JSON.parse(argsJson) as unknown;
    return typeof parsed === "object" && parsed !== null && !Array.isArray(parsed)
      ? (parsed as Record<string, unknown>)
      : {};
  } catch {
    return {};
  }
}

/** Generates a concise human-readable label for a tool call in the timeline. */
export function getToolFriendlyTitle(name: string, argsJson: string): string {
  const n = name.toLowerCase();
  const args = parseArgsObject(argsJson);

  if (n === "read_file" || n === "read_files" || n === "memory_read") {
    const paths = Array.isArray(args.paths) ? (args.paths as string[]) : [];
    const rawFirst =
      typeof args.path === "string"
        ? args.path
        : typeof args.file === "string"
          ? args.file
          : (paths[0] ?? "");
    const first = rawFirst
      ? rawFirst
          .split(/[/\\]/)
          .pop()
          ?.replace(/#\d+.*$/, "")
      : "";
    return first ? `Reading ${first}` : "Reading file";
  }

  if (n === "edit_file" || n === "memory_edit") {
    const ops = Array.isArray(args.operations)
      ? (args.operations as Array<Record<string, unknown>>)
      : [];
    const rawPath = String(ops[0]?.path ?? ops[0]?.file ?? args.path ?? args.file ?? "");
    const base = rawPath ? rawPath.split(/[/\\]/).pop() : "";
    if (ops.length > 1 && base) {
      return `Editing ${base} (+${ops.length - 1})`;
    }
    return base ? `Editing ${base}` : "Editing file";
  }

  if (n === "write_file" || n === "memory_write") {
    const ops = Array.isArray(args.operations)
      ? (args.operations as Array<Record<string, unknown>>)
      : [];
    const rawPath = String(ops[0]?.path ?? ops[0]?.file ?? args.path ?? args.file ?? "");
    const base = rawPath ? rawPath.split(/[/\\]/).pop() : "";
    return base ? `Writing ${base}` : "Writing file";
  }

  if (n === "list_dir" || n === "memory_list") {
    const p = typeof args.path === "string" ? args.path.split(/[/\\]/).pop() || args.path : "";
    return p ? `Listing ${p}` : "Listing directory";
  }

  if (n === "grep_search" || n === "memory_search") {
    return typeof args.pattern === "string" ? `Searching "${args.pattern}"` : "Searching files";
  }

  if (n === "glob_search") {
    return typeof args.pattern === "string" ? `Finding "${args.pattern}"` : "Finding files";
  }

  if (n === "web_search") {
    return typeof args.query === "string" ? `Web search: "${args.query}"` : "Web search";
  }

  if (n === "web_fetch") {
    return typeof args.url === "string" ? `Fetching ${args.url}` : "Fetching URL";
  }

  if (n === "run_command") {
    return typeof args.command === "string" ? `Running: ${args.command}` : "Running command";
  }

  if (n === "manage_task") {
    const action = typeof args.action === "string" ? args.action : "";
    const taskId = typeof args.task_id === "string" ? ` (${args.task_id})` : "";
    return action ? `Manage task · ${action}${taskId}` : "Manage task";
  }

  if (n === "subagent") {
    return typeof args.title === "string" ? `Subagent: ${args.title}` : "Running subagent";
  }

  if (n === "todo_create") {
    const count = Array.isArray(args.items) ? args.items.length : 0;
    return count > 0 ? `Created ${count} todo${count === 1 ? "" : "s"}` : "Created todos";
  }

  if (n === "todo_update") {
    return "Updated todos";
  }

  if (n === "todo_list") {
    return "Listed todos";
  }

  if (n === "browser_tabs") {
    const action = typeof args.action === "string" ? args.action : "list";
    if (action === "open" && typeof args.url === "string") return `Opening tab ${args.url}`;
    if (action === "switch") return `Switching browser tab`;
    if (action === "close") return `Closing browser tab`;
    return "Listing browser tabs";
  }

  if (n === "browser_navigate") {
    const action = typeof args.action === "string" ? args.action : "goto";
    if (action === "goto" && typeof args.url === "string") return `Navigating to ${args.url}`;
    return `Browser ${action}`;
  }

  if (n === "browser_snapshot") {
    return args.include_screenshot ? "Snapshotting page (with screenshot)" : "Snapshotting page";
  }

  if (n === "browser_click") {
    return typeof args.ref === "string"
      ? `Clicking [${args.ref.replace(/^\[|\]$/g, "")}]`
      : "Clicking element";
  }

  if (n === "browser_fill") {
    const count = Array.isArray(args.fields) ? args.fields.length : 0;
    return count > 0
      ? `Filling ${count} form field${count === 1 ? "" : "s"}`
      : "Filling form fields";
  }

  if (n === "browser_scroll") {
    const dir = typeof args.direction === "string" ? args.direction : "down";
    return `Scrolling ${dir}`;
  }

  return `Running ${name}`;
}

/** Builds the summary prefix for a completed WorkGroup header. */
export function getWorkGroupSummaryText(items: WorkGroupItem[]): string {
  const toolCount = items.filter((i) => i.kind === "tool").length;
  const hasThinking = items.some((i) => i.kind === "thinking");

  if (hasThinking && toolCount > 0) {
    return `Thought · ${toolCount} tool call${toolCount > 1 ? "s" : ""}`;
  }
  if (hasThinking) {
    return "Thought process";
  }
  if (toolCount > 0) {
    return `${toolCount} tool call${toolCount > 1 ? "s" : ""}`;
  }
  return "Activity";
}

function formatWorkGroupHeaderLabel(data: WorkGroupData): string {
  if (data.is_active) {
    return data.elapsed_secs > 0 ? `Working... ${data.elapsed_secs}s` : "Working...";
  }
  const baseSummary = getWorkGroupSummaryText(data.items);
  return `${baseSummary} · Worked for ${Math.max(1, data.elapsed_secs)}s`;
}

function updateSpineLine(row: HTMLElement, idx: number, totalCount: number): void {
  const line = row.querySelector(".work-group-timeline-line");
  if (!line) return;
  if (totalCount === 1) {
    line.className = "work-group-timeline-line single";
  } else if (idx === 0) {
    line.className = "work-group-timeline-line first";
  } else if (idx === totalCount - 1) {
    line.className = "work-group-timeline-line last";
  } else {
    line.className = "work-group-timeline-line middle";
  }
}

function createSpecificToolCard(item: WorkGroupItem & { kind: "tool" }): HTMLElement {
  const name = item.tool_name.toLowerCase();
  if (name === "subagent") {
    return renderSubagentCard(item);
  }
  if (isEditTool(name)) {
    return renderFileModificationCard(item);
  }
  if (isReadTool(name)) {
    return renderFileReadCard(item);
  }
  if (name === "run_command" || name === "bash" || name === "exec") {
    return renderCommandCard(item);
  }
  if (isSearchTool(name) || isListTool(name)) {
    return renderSearchCard(item);
  }
  if (isTodoTool(name)) {
    return renderTodoCard(item);
  }
  if (isWebTool(name)) {
    return renderWebCard(item);
  }
  return renderGenericToolCard(item);
}

function createToolDetailBody(item: WorkGroupItem & { kind: "tool" }): HTMLElement {
  const detailBody = document.createElement("div");
  detailBody.className = "tool-detail-body";
  detailBody.appendChild(createSpecificToolCard(item));
  return detailBody;
}

function syncToolTitleElement(toolTitle: HTMLElement, item: WorkGroupToolItem): void {
  const pres = buildToolHeaderPresentation(
    item.tool_name,
    item.tool_args,
    item.tool_status,
    item.tool_title,
  );
  if (item.file_outcomes?.length) {
    // Requested hunks can fail, so only the persisted comparison shows authoritative totals.
    pres.extraSuffix = null;
    if (item.file_outcomes.some((f) => f.status !== "ok")) pres.diffStats = null;
    if (item.tool_status === "failed") pres.verb = "Failed";
  }
  const signature = JSON.stringify([
    pres.isFileTool,
    pres.verb,
    pres.fileIconSrc,
    pres.fileName,
    pres.extraSuffix,
    pres.diffStats?.insertions ?? null,
    pres.diffStats?.deletions ?? null,
    pres.fallbackTitle,
  ]);

  if (toolTitle.getAttribute("data-title-sig") === signature) {
    return;
  }
  toolTitle.setAttribute("data-title-sig", signature);

  if (!pres.isFileTool || !pres.fileName) {
    const fallbackSpan = document.createElement("span");
    fallbackSpan.className = "tool-title-fallback";
    fallbackSpan.textContent = pres.fallbackTitle;
    toolTitle.replaceChildren(fallbackSpan);
    return;
  }

  const children: Node[] = [];

  const verbSpan = document.createElement("span");
  verbSpan.className = "tool-title-verb";
  verbSpan.textContent = pres.verb;
  children.push(verbSpan);

  if (pres.fileIconSrc) {
    const iconImg = document.createElement("img");
    iconImg.className = "work-group-tool-file-icon";
    iconImg.src = pres.fileIconSrc;
    iconImg.alt = "";
    iconImg.setAttribute("aria-hidden", "true");
    children.push(iconImg);
  }

  const nameSpan = document.createElement("span");
  nameSpan.className = "tool-title-filename";
  nameSpan.textContent = pres.fileName;
  children.push(nameSpan);

  if (pres.extraSuffix) {
    const extraSpan = document.createElement("span");
    extraSpan.className = "tool-title-extra";
    extraSpan.textContent = pres.extraSuffix;
    children.push(extraSpan);
  }

  if (pres.diffStats) {
    const statsSpan = document.createElement("span");
    statsSpan.className = "tool-title-diff-stats";

    const addSpan = document.createElement("span");
    addSpan.className = "tool-diff-stat-add";
    addSpan.textContent = `+${pres.diffStats.insertions}`;

    const delSpan = document.createElement("span");
    delSpan.className = "tool-diff-stat-del";
    delSpan.textContent = `-${pres.diffStats.deletions}`;

    statsSpan.appendChild(addSpan);
    statsSpan.appendChild(delSpan);
    children.push(statsSpan);
  }

  toolTitle.replaceChildren(...children);
}

// File rows expand independently, even when several share a single call ID.
function renderFileRow(activity: FileActivity, idx: number, count: number): HTMLElement {
  const { item, path, diagnostic, read } = activity;
  const row = renderTimelineItemRow(item, idx, count, () => {}, false);
  const content = row.querySelector<HTMLElement>(".work-group-timeline-content")!;
  const header = row.querySelector<HTMLButtonElement>("button")!;
  const direct = item.tool_status === "completed";
  header.title = path;
  const details = document.createElement("details");
  details.className = "file-activity-details";
  const summary = document.createElement("summary");
  summary.textContent = read ? "View original excerpt" : "View tool result";
  details.append(summary);
  details.addEventListener("toggle", () => {
    if (details.open && !details.querySelector(".tool-detail-body")) {
      const body = document.createElement("div");
      body.className = "tool-detail-body";
      body.append(
        read && item.tool_status !== "failed"
          ? renderFileReadCard(item)
          : renderGenericToolCard(item),
      );
      details.append(body);
    }
  });
  if (direct) {
    header.removeAttribute("aria-expanded");
    header.querySelector(".work-group-tool-chevron")?.remove();
    header.setAttribute("aria-label", (read ? "Open file " : "Review changes in ") + path);
    header.addEventListener("click", async () => {
      try {
        const { navigateFile } = await import("./file-navigation.js");
        if (header.isConnected) await navigateFile(activity);
      } catch (error) {
        summary.textContent = String(error);
        details.open = true;
      }
    });
  } else {
    header.addEventListener("click", () => {
      details.open = !details.open;
      header.setAttribute("aria-expanded", String(details.open));
    });
  }
  if (diagnostic) {
    const note = document.createElement("div");
    note.className = "file-activity-diagnostic";
    note.textContent = diagnostic;
    content.append(note);
  }
  if (item.tool_status !== "running") content.append(details);
  else header.disabled = true;
  return row;
}

// Track last rendered thinking payload per element so unrelated tool ticks
// never re-parse unchanged Markdown, and active->settled triggers KaTeX finalization.
const thinkingRenderState = new WeakMap<Element, { text: string; isActive: boolean }>();

function syncThinkingElement(
  textBlock: HTMLElement,
  text: string,
  isActive: boolean,
  isInitialMount: boolean,
): void {
  const prev = thinkingRenderState.get(textBlock);
  if (prev && prev.text === text && prev.isActive === isActive) {
    return;
  }
  thinkingRenderState.set(textBlock, { text, isActive });

  if (isInitialMount) {
    // Render immediately on mount so the first paint isn't blank before rAF flushes.
    renderMarkdownIntoElement(textBlock, text, { renderMath: !isActive });
    return;
  }

  if (isActive) {
    liveMarkdownRenderer.queueStreamUpdate(textBlock, text, { renderMath: false });
  } else {
    liveMarkdownRenderer.finalizeStream(textBlock, text, { renderMath: true });
  }
}

// A wrapper occupies one slot in the original timeline. Only replace its
// children when the streamed arguments, progress or final result change.
const fileRows = new WeakMap<HTMLElement, WorkGroupToolItem>();
function syncTimelineSlot(
  existing: HTMLElement | undefined,
  item: WorkGroupItem,
  idx: number,
  count: number,
  toggle: (idx: number) => void,
  isActive: boolean,
) {
  const previous = existing && fileRows.get(existing);
  if (
    item.kind === "tool" &&
    previous &&
    previous.call_id === item.call_id &&
    previous.tool_args === item.tool_args &&
    previous.tool_status === item.tool_status &&
    previous.tool_result === item.tool_result &&
    previous.file_outcomes === item.file_outcomes
  )
    return existing!;
  if (item.kind === "tool" && ["desktop", "vscode"].includes(appState.getHostKind())) {
    const files = fileActivities(item);
    if (files.length) {
      const slot = document.createElement("div");
      slot.style.display = "contents";
      files.forEach((file, i) =>
        slot.append(renderFileRow(file, idx + i, count + files.length - 1)),
      );
      fileRows.set(slot, { ...item });
      return slot;
    }
  }
  if (existing && existing.dataset.itemKind === item.kind) {
    updateTimelineItemRow(existing, item, idx, count, isActive);
    return existing;
  }
  return renderTimelineItemRow(item, idx, count, toggle, isActive);
}

function renderTimelineItemRow(
  item: WorkGroupItem,
  idx: number,
  totalCount: number,
  onToggleItem: (itemIdx: number) => void,
  isActive: boolean,
): HTMLElement {
  const row = document.createElement("div");
  row.className = "work-group-timeline-row";
  row.setAttribute("data-item-kind", item.kind);
  row.setAttribute("data-item-idx", String(idx));

  const spine = document.createElement("div");
  spine.className = "work-group-timeline-spine";

  const line = document.createElement("div");
  spine.appendChild(line);

  const mask = document.createElement("div");
  mask.className = "work-group-timeline-mask";
  spine.appendChild(mask);

  const icon = document.createElement("span");
  if (item.kind === "thinking") {
    icon.className = "ui-icon icon-tool-thinking work-group-timeline-icon";
  } else {
    const iconClass = getItemIconClass(item.tool_name);
    icon.className = `ui-icon ${iconClass} work-group-timeline-icon status-${item.tool_status}`;
  }
  icon.setAttribute("aria-hidden", "true");
  spine.appendChild(icon);
  row.appendChild(spine);

  const content = document.createElement("div");
  content.className = "work-group-timeline-content";

  if (item.kind === "thinking") {
    const textBlock = document.createElement("div");
    textBlock.className = "work-group-thinking-text markdown-body";
    syncThinkingElement(textBlock, item.thinking_text, isActive, true);
    content.appendChild(textBlock);
  } else {
    const toolHeader = document.createElement("button");
    toolHeader.type = "button";
    toolHeader.className = "work-group-tool-header";
    toolHeader.setAttribute("aria-expanded", String(item.is_expanded));

    const toolTitle = document.createElement("span");
    toolTitle.className = `work-group-tool-title ${item.tool_status === "running" ? "running" : ""}`;
    syncToolTitleElement(toolTitle, item);

    const subChevron = document.createElement("span");
    subChevron.className = `ui-icon icon-tool-chevron work-group-tool-chevron ${
      item.is_expanded ? "expanded" : ""
    }`;
    subChevron.setAttribute("aria-hidden", "true");

    toolHeader.appendChild(toolTitle);
    toolHeader.appendChild(subChevron);
    toolHeader.addEventListener("click", (e) => {
      e.stopPropagation();
      const currentIdx = Number.parseInt(row.getAttribute("data-item-idx") || String(idx), 10);
      onToggleItem(currentIdx);
    });
    content.appendChild(toolHeader);

    if (item.is_expanded) {
      content.appendChild(createToolDetailBody(item));
    }
  }

  row.appendChild(content);
  updateSpineLine(row, idx, totalCount);
  return row;
}

function updateTimelineItemRow(
  row: HTMLElement,
  item: WorkGroupItem,
  idx: number,
  totalCount: number,
  isActive: boolean,
): void {
  row.setAttribute("data-item-idx", String(idx));
  updateSpineLine(row, idx, totalCount);

  if (item.kind === "thinking") {
    const textBlock = row.querySelector<HTMLElement>(".work-group-thinking-text");
    if (textBlock) {
      syncThinkingElement(textBlock, item.thinking_text, isActive, false);
    }
    return;
  }

  const toolHeader = row.querySelector(".work-group-tool-header");
  toolHeader?.setAttribute("aria-expanded", String(item.is_expanded));

  const toolTitle = row.querySelector(".work-group-tool-title") as HTMLElement | null;
  if (toolTitle) {
    toolTitle.classList.toggle("running", item.tool_status === "running");
    syncToolTitleElement(toolTitle, item);
  }

  const icon = row.querySelector(".work-group-timeline-icon");
  if (icon) {
    icon.className = `ui-icon ${getItemIconClass(item.tool_name)} work-group-timeline-icon status-${item.tool_status}`;
  }

  const subChevron = row.querySelector(".work-group-tool-chevron");
  subChevron?.classList.toggle("expanded", item.is_expanded);

  const content = row.querySelector(".work-group-timeline-content");
  const existingBody = row.querySelector(".tool-detail-body") as HTMLElement | null;

  if (item.is_expanded) {
    if (!existingBody && content) {
      content.appendChild(createToolDetailBody(item));
    } else if (existingBody) {
      existingBody.replaceChildren(createSpecificToolCard(item));
    }
  } else if (existingBody) {
    existingBody.remove();
  }
}

function mountOrbCanvas(
  header: HTMLElement,
  beforeEl: Element | null,
  existingOrbRenderer: ThinkingOrbRenderer | null,
): ThinkingOrbRenderer | null {
  const preferences = appState.getUiPreferences();
  if (!preferences.show_live_orb) {
    existingOrbRenderer?.destroy();
    return null;
  }
  const orbContainer = document.createElement("div");
  orbContainer.className = "work-group-orb-container";

  const canvas = document.createElement("canvas");
  canvas.className = "work-group-orb-canvas";
  orbContainer.appendChild(canvas);
  header.insertBefore(orbContainer, beforeEl);

  if (existingOrbRenderer) {
    existingOrbRenderer.attachCanvas(canvas);
    existingOrbRenderer.setState(preferences.thinking_orb_style);
    existingOrbRenderer.setSpeed(preferences.orb_speed_multiplier);
    existingOrbRenderer.start();
    return existingOrbRenderer;
  }

  try {
    const renderer = new ThinkingOrbRenderer(canvas, {
      state: preferences.thinking_orb_style,
      size: 20,
      speed: preferences.orb_speed_multiplier,
      dark: true,
    });
    renderer.start();
    return renderer;
  } catch {
    return null;
  }
}

/**
 * Synchronizes a WorkGroup DOM container in-place, preserving active orb animations
 * and expanded tool card state during high-frequency streaming updates.
 */
export function syncWorkGroupElement(
  existingContainer: HTMLElement | null,
  data: WorkGroupData,
  onToggleExpand: () => void,
  onToggleItem: (itemIdx: number) => void,
  existingOrbRenderer?: ThinkingOrbRenderer | null,
): { element: HTMLElement; orbRenderer: ThinkingOrbRenderer | null } {
  let orbRenderer = existingOrbRenderer ?? null;

  if (!existingContainer) {
    const container = document.createElement("div");
    container.className = `work-group-container ${data.is_expanded ? "expanded" : ""}`;

    const header = document.createElement("button");
    header.type = "button";
    header.className = "work-group-header";
    header.setAttribute("aria-expanded", String(data.is_expanded));

    const summary = document.createElement("span");
    summary.className = `work-group-summary-text ${data.is_active ? "active" : ""}`;
    summary.textContent = formatWorkGroupHeaderLabel(data);
    header.appendChild(summary);

    if (data.is_active) {
      orbRenderer = mountOrbCanvas(header, summary, orbRenderer);
    }

    const chevron = document.createElement("span");
    chevron.className = "ui-icon icon-tool-chevron work-group-chevron";
    chevron.setAttribute("aria-hidden", "true");
    header.appendChild(chevron);

    header.addEventListener("click", (e) => {
      e.stopPropagation();
      onToggleExpand();
    });
    container.appendChild(header);

    const timeline = document.createElement("div");
    timeline.className = "work-group-timeline";
    data.items.forEach((item, idx) => {
      timeline.appendChild(
        syncTimelineSlot(undefined, item, idx, data.items.length, onToggleItem, data.is_active),
      );
    });
    container.appendChild(timeline);

    return { element: container, orbRenderer };
  }

  existingContainer.classList.toggle("expanded", data.is_expanded);
  const header = existingContainer.querySelector(".work-group-header") as HTMLElement | null;
  header?.setAttribute("aria-expanded", String(data.is_expanded));
  const summary = existingContainer.querySelector(".work-group-summary-text") as HTMLElement | null;

  const preferences = appState.getUiPreferences();
  if (data.is_active && preferences.show_live_orb) {
    const existingOrb = existingContainer.querySelector(".work-group-orb-container");
    if (!existingOrb && header) {
      orbRenderer = mountOrbCanvas(header, summary || header.firstElementChild, orbRenderer);
    } else if (orbRenderer) {
      orbRenderer.setState(preferences.thinking_orb_style);
      orbRenderer.setSpeed(preferences.orb_speed_multiplier);
    }
  } else {
    existingContainer.querySelector(".work-group-orb-container")?.remove();
    if (orbRenderer) {
      orbRenderer.destroy();
      orbRenderer = null;
    }
  }

  if (summary) {
    summary.classList.toggle("active", data.is_active);
    const label = formatWorkGroupHeaderLabel(data);
    if (summary.textContent !== label) {
      summary.textContent = label;
    }
  }

  let timeline = existingContainer.querySelector(".work-group-timeline") as HTMLElement | null;
  if (!timeline) {
    timeline = document.createElement("div");
    timeline.className = "work-group-timeline";
    existingContainer.appendChild(timeline);
  }

  const totalCount = data.items.length;
  const existingRows = Array.from(timeline.children) as HTMLElement[];
  while (existingRows.length > totalCount) {
    const removed = existingRows.pop();
    const thinkingEl = removed?.querySelector<HTMLElement>(".work-group-thinking-text");
    if (thinkingEl) {
      liveMarkdownRenderer.cleanupElement(thinkingEl);
    }
    removed?.remove();
  }

  data.items.forEach((item, idx) => {
    const existingRow = existingRows[idx];
    const next = syncTimelineSlot(
      existingRow,
      item,
      idx,
      totalCount,
      onToggleItem,
      data.is_active,
    );
    if (!existingRow) timeline!.append(next);
    else if (next !== existingRow) existingRow.replaceWith(next);
  });
  const rows = timeline.querySelectorAll<HTMLElement>(".work-group-timeline-row");
  rows.forEach((row, i) => updateSpineLine(row, i, rows.length));

  return { element: existingContainer, orbRenderer };
}

/** Creates a brand-new WorkGroup DOM element. */
export function renderWorkGroupElement(
  data: WorkGroupData,
  onToggleExpand: () => void,
  onToggleItem: (itemIdx: number) => void,
  existingOrbRenderer?: ThinkingOrbRenderer | null,
): { element: HTMLElement; orbRenderer: ThinkingOrbRenderer | null } {
  return syncWorkGroupElement(null, data, onToggleExpand, onToggleItem, existingOrbRenderer);
}
