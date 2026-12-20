/**
 * Pure state, layout threshold, and session-item extraction helpers for the
 * Session Summary / Overview Panel (`apps/ui/src/ts/main-content/summary-panel/state.ts`).
 *
 * Kept 100% DOM-free so surface gating, docked-vs-floating breakpoints, and
 * `Artifacts` / `Media` extraction can be unit-tested in Node.
 */

import { getSessionActions } from "../../right-sidebar/sessionActions.js";
import type { AppStateSnapshot, SummaryPanelModeOverride } from "../../shared/state.js";
import type { HostKind, SessionSummary } from "../../shared/types.js";
import { computeToolEditDiffStats } from "../messages/asistant/work-group/tool-file-meta.js";
import type { WorkGroupToolItem } from "../messages/asistant/work-group/types.js";
import type { UiConversationItem } from "../messages/shared/types.js";
import type {
  SummaryArtifactItem,
  SummaryBackgroundTaskItem,
  SummaryCommandItem,
  SummaryMediaItem,
  SummaryModifiedFileItem,
  SummaryPanelDisplayModel,
  SummaryPanelLayoutMode,
  SummaryTouchedFileItem,
} from "./types.js";

/**
 * Minimum `#main-workspace-stage` width (px) needed to dock the Summary Panel
 * beside the conversation column while preserving >= ~470px for messages/input.
 */
export const SUMMARY_DOCK_MIN_STAGE_WIDTH_PX = 780;

/** Width (px) of the docked / floating Summary Panel card on Desktop. */
export const SUMMARY_PANEL_WIDTH_PX = 292;

/** Local hosts can open the summary for either mode. Mobile requires a connected cockpit. */
export function isSummaryPanelEligible(
  snapshot: AppStateSnapshot,
  sessions: readonly SessionSummary[],
): boolean {
  if (!snapshot.activeSessionId) return false;
  const session = sessions.find((item) => item.id === snapshot.activeSessionId);
  if (session && session.mode !== snapshot.activeMode) return false;
  return snapshot.hostKind !== "mobile" || snapshot.remoteStatus.connected;
}

/**
 * Resolves whether `#summary-panel` renders as `"hidden"`, `"docked"`,
 * `"floating"`, or `"bottom-sheet"`.
 */
export function resolveSummaryPanelLayoutMode(opts: {
  eligible: boolean;
  overviewOpen: boolean;
  hostKind: HostKind;
  stageWidthPx: number;
  modeOverride?: SummaryPanelModeOverride;
}): SummaryPanelLayoutMode {
  if (!opts.eligible || !opts.overviewOpen) {
    return "hidden";
  }

  if (opts.hostKind === "mobile") {
    return "bottom-sheet";
  }

  if (opts.hostKind !== "desktop") return "floating";

  const hasEnoughSpaceToDock = opts.stageWidthPx >= SUMMARY_DOCK_MIN_STAGE_WIDTH_PX;
  if (!hasEnoughSpaceToDock) {
    return "floating";
  }

  return opts.modeOverride === "floating" ? "floating" : "docked";
}

function parseArgsSafe(raw: string): Record<string, unknown> {
  if (!raw) return {};
  try {
    let parsed: unknown = JSON.parse(raw);
    while (typeof parsed === "string") {
      parsed = JSON.parse(parsed);
    }
    return typeof parsed === "object" && parsed !== null && !Array.isArray(parsed)
      ? (parsed as Record<string, unknown>)
      : {};
  } catch {
    return {};
  }
}

function normalizePathKey(rawPath: string): string {
  return rawPath
    .trim()
    .replace(/\\/g, "/")
    .replace(/#\d+.*$/, "")
    .toLowerCase();
}

function extractBasename(rawPath: string): string {
  const clean = rawPath.trim().replace(/#\d+.*$/, "");
  const parts = clean.split(/[/\\]/).filter(Boolean);
  return parts.length > 0 ? parts[parts.length - 1] : clean;
}

function formatArtifactTitle(filePath: string, explicitTitle?: string): string {
  if (explicitTitle && explicitTitle.trim()) {
    return explicitTitle.trim();
  }
  const base = extractBasename(filePath);
  const lower = base.toLowerCase();
  if (lower === "summary.md" || lower === "walkthrough.md") {
    return "Walkthrough";
  }
  if (lower === "plan.md" || lower.includes("implementation_plan")) {
    return "Implementation Plan";
  }
  const withoutExt = base
    .replace(/\.[^.]+$/, "")
    .replace(/[_-]+/g, " ")
    .trim();
  if (!withoutExt) {
    return base || "Artifact";
  }
  return withoutExt.replace(/\b\w/g, (c) => c.toUpperCase());
}

function classifyArtifactKind(
  filePath: string,
  toolName: string,
): "walkthrough" | "plan" | "document" {
  const lower = filePath.toLowerCase();
  if (lower.includes("walkthrough") || lower.endsWith("summary.md")) {
    return "walkthrough";
  }
  if (toolName === "create_plan" || lower.includes("plan")) {
    return "plan";
  }
  return "document";
}

function isWorkspaceArtifactPath(filePath: string): boolean {
  const norm = filePath.trim().replace(/\\/g, "/").toLowerCase();
  if (!norm) return false;
  return (
    norm.includes("/.operon/") ||
    norm.startsWith(".operon/") ||
    norm.endsWith("/summary.md") ||
    norm.endsWith("/plan.md") ||
    norm.endsWith("/walkthrough.md") ||
    norm === "summary.md" ||
    norm === "plan.md" ||
    norm === "walkthrough.md"
  );
}

function extractPathsFromToolItem(item: WorkGroupToolItem): string[] {
  const args = parseArgsSafe(item.tool_args);
  const results: string[] = [];

  if (Array.isArray(args.paths)) {
    for (const entry of args.paths) {
      if (typeof entry === "string" && entry.trim()) {
        results.push(entry.trim().replace(/#\d+.*$/, ""));
      }
    }
  }
  if (Array.isArray(args.operations)) {
    for (const op of args.operations) {
      if (op && typeof op === "object") {
        const opRecord = op as Record<string, unknown>;
        const candidate = opRecord.path ?? opRecord.file ?? opRecord.file_path;
        if (typeof candidate === "string" && candidate.trim()) {
          results.push(candidate.trim().replace(/#\d+.*$/, ""));
        }
      }
    }
  }
  const single = args.path ?? args.file ?? args.file_path ?? args.target_path;
  if (typeof single === "string" && single.trim()) {
    results.push(single.trim().replace(/#\d+.*$/, ""));
  }

  return results;
}

/**
 * Derives session-scoped **Artifacts**, **Media**, modified files (Review),
 * touched files (Files), and executed commands (Terminal) from `UiConversationItem[]`.
 */
export function extractSummaryItemsFromMessages(items: readonly UiConversationItem[]): {
  artifacts: SummaryArtifactItem[];
  backgroundTasks: SummaryBackgroundTaskItem[];
  media: SummaryMediaItem[];
  modifiedFiles: SummaryModifiedFileItem[];
  touchedFiles: SummaryTouchedFileItem[];
  commands: SummaryCommandItem[];
} {
  const artifactMap = new Map<string, SummaryArtifactItem>();
  const backgroundTaskMap = new Map<string, SummaryBackgroundTaskItem>();
  const mediaMap = new Map<string, SummaryMediaItem>();
  const modifiedMap = new Map<string, SummaryModifiedFileItem>();
  const touchedMap = new Map<string, SummaryTouchedFileItem>();
  const commands: SummaryCommandItem[] = [];

  for (const item of items) {
    if (item.kind === "user") {
      for (const att of item.attachments) {
        if (!mediaMap.has(att.media_id)) {
          mediaMap.set(att.media_id, {
            mediaId: att.media_id,
            filename: att.filename,
            mimeType: att.mime_type,
            sizeBytes: att.size_bytes,
          });
        }
      }
      continue;
    }

    if (item.kind !== "assistant") {
      continue;
    }

    for (const block of item.blocks) {
      if (block.kind !== "work_group") {
        continue;
      }

      for (const wgItem of block.data.items) {
        if (wgItem.kind !== "tool") {
          continue;
        }

        const toolName = wgItem.tool_name.toLowerCase();
        const args = parseArgsSafe(wgItem.tool_args);

        // 1. Shell commands (Terminal preview + Background Tasks)
        if (toolName === "run_command") {
          const cmdText = String(args.command ?? args.cmd ?? wgItem.tool_title ?? "").trim();
          if (cmdText) {
            commands.push({
              callId: wgItem.call_id,
              command: cmdText,
              status: wgItem.tool_status,
              outputPreview: wgItem.tool_result || "",
            });
          }
          const bgMatch = /still running in background \(task_id:\s*(task_[a-zA-Z0-9_]+)\)/.exec(
            wgItem.tool_result || "",
          );
          if (bgMatch?.[1]) {
            backgroundTaskMap.set(bgMatch[1], {
              taskId: bgMatch[1],
              command: cmdText || bgMatch[1],
              status: "running",
            });
          }
          continue;
        }

        if (toolName === "manage_task") {
          const taskId = typeof args.task_id === "string" ? args.task_id.trim() : "";
          const action = typeof args.action === "string" ? args.action.trim() : "";
          const resultText = wgItem.tool_result || "";
          if (taskId) {
            const existing = backgroundTaskMap.get(taskId);
            const cmdLine =
              existing?.command ||
              /^Command:\s*(.+)$/m.exec(resultText)?.[1]?.trim() ||
              taskId;
            if (action === "kill" && !resultText.startsWith("=== ERROR:")) {
              backgroundTaskMap.set(taskId, {
                taskId,
                command: cmdLine,
                status: "completed",
              });
            } else if (action === "status" && !resultText.startsWith("=== ERROR:")) {
              const statusMatch = /^Status:\s*([^\r\n|]+)/m.exec(resultText)?.[1]?.trim() ?? "";
              const nextStatus: "running" | "completed" | "failed" =
                statusMatch.startsWith("running")
                  ? "running"
                  : statusMatch.startsWith("exited (code 0)") || statusMatch.startsWith("killed")
                    ? "completed"
                    : statusMatch.startsWith("exited (") || statusMatch.startsWith("failed")
                      ? "failed"
                      : existing?.status ?? "running";
              backgroundTaskMap.set(taskId, {
                taskId,
                command: cmdLine,
                status: nextStatus,
              });
            }
          }
          continue;
        }

        // 2. Plan / Walkthrough / .operon/ Artifacts
        if (toolName === "create_plan") {
          const planTitle = typeof args.title === "string" ? args.title : undefined;
          // The executor can slugify a custom title. Prefer its actual output
          // filename over a guessed PLAN.md when linking to the native editor.
          const createdPath = /^=== Plan Created ===\r?\nPath: (.+)$/m.exec(
            wgItem.tool_result,
          )?.[1];
          const planFile = createdPath?.split(/[\\/]/).pop();
          const rawPath = String(
            args.path ?? args.file_path ?? ".operon/" + (planFile || "PLAN.md"),
          );
          const key = normalizePathKey(rawPath);
          const content =
            typeof args.content === "string" ? args.content : wgItem.tool_result || "";
          artifactMap.set(key, {
            id: `art_${key}`,
            title: formatArtifactTitle(rawPath, planTitle),
            path: rawPath,
            kind: "plan",
            previewContent: content,
          });
        }

        const paths = extractPathsFromToolItem(wgItem);

        // 3. Modified files (Review) & workspace artifacts
        if (
          toolName === "edit_file" ||
          toolName === "write_file" ||
          toolName === "memory_edit" ||
          toolName === "memory_write"
        ) {
          const stats = computeToolEditDiffStats(toolName, wgItem.tool_args);
          for (const rawPath of paths) {
            const key = normalizePathKey(rawPath);
            if (!key) continue;

            if (isWorkspaceArtifactPath(rawPath)) {
              const opContent =
                typeof args.content === "string"
                  ? args.content
                  : Array.isArray(args.operations) &&
                      typeof (args.operations[0] as Record<string, unknown> | undefined)
                        ?.content === "string"
                    ? String((args.operations[0] as Record<string, unknown>).content)
                    : wgItem.tool_result || "";
              artifactMap.set(key, {
                id: `art_${key}`,
                title: formatArtifactTitle(rawPath),
                path: rawPath,
                kind: classifyArtifactKind(rawPath, toolName),
                previewContent: opContent,
              });
            }

            const prev = modifiedMap.get(key);
            modifiedMap.set(key, {
              path: rawPath,
              fileName: extractBasename(rawPath),
              insertions: (prev?.insertions ?? 0) + (stats?.insertions ?? 0),
              deletions: (prev?.deletions ?? 0) + (stats?.deletions ?? 0),
              status: wgItem.tool_status,
            });

            if (!touchedMap.has(key)) {
              touchedMap.set(key, {
                path: rawPath,
                fileName: extractBasename(rawPath),
                action: toolName.includes("write") ? "Modified" : "Edited",
              });
            }
          }
          continue;
        }

        // 4. Read / Media view files
        if (toolName === "read_files" || toolName === "read_file" || toolName === "memory_read") {
          for (const rawPath of paths) {
            const key = normalizePathKey(rawPath);
            if (key && !touchedMap.has(key)) {
              touchedMap.set(key, {
                path: rawPath,
                fileName: extractBasename(rawPath),
                action: "Read",
              });
            }
          }
          continue;
        }
      }
    }
  }

  return {
    artifacts: Array.from(artifactMap.values()),
    backgroundTasks: Array.from(backgroundTaskMap.values()),
    media: Array.from(mediaMap.values()),
    modifiedFiles: Array.from(modifiedMap.values()),
    touchedFiles: Array.from(touchedMap.values()),
    commands,
  };
}

/** Formats byte sizes into concise labels (`420 B`, `18 KB`, `1.4 MB`). */
export function formatMediaSizeLabel(bytes: number): string {
  if (!Number.isFinite(bytes) || bytes <= 0) {
    return "";
  }
  if (bytes < 1024) {
    return `${bytes} B`;
  }
  if (bytes < 1024 * 1024) {
    return `${Math.round(bytes / 1024)} KB`;
  }
  return `${(bytes / (1024 * 1024)).toFixed(1)} MB`;
}

/** Computes the complete Summary Panel presentation model from shared reactive stores. */
export function buildSummaryPanelDisplayModel(
  snapshot: AppStateSnapshot,
  sessions: readonly SessionSummary[],
  messageItems: readonly UiConversationItem[],
  stageWidthPx: number,
): SummaryPanelDisplayModel {
  const activeSession =
    snapshot.activeSessionId !== null
      ? (sessions.find((s) => s.id === snapshot.activeSessionId) ?? null)
      : null;

  const eligible = isSummaryPanelEligible(snapshot, sessions);
  const layoutMode = resolveSummaryPanelLayoutMode({
    eligible,
    overviewOpen: snapshot.overviewOpen,
    hostKind: snapshot.hostKind,
    stageWidthPx,
    modeOverride: snapshot.summaryPanelModeOverride,
  });

  const canDock =
    snapshot.hostKind === "desktop" && stageWidthPx >= SUMMARY_DOCK_MIN_STAGE_WIDTH_PX;

  const extracted = extractSummaryItemsFromMessages(messageItems);
  const navActions = getSessionActions(snapshot).map((action) => ({
    ...action,
    count: 0,
    isActive: snapshot.rightSidebarOpen && snapshot.rightSidebarTab === action.id,
  }));

  return {
    hostKind: snapshot.hostKind,
    eligible,
    isOpen: layoutMode !== "hidden",
    layoutMode,
    canDock,
    activeSession,
    navActions,
    artifacts: extracted.artifacts,
    backgroundTasks: extracted.backgroundTasks,
    media: extracted.media,
    modifiedFiles: extracted.modifiedFiles,
    touchedFiles: extracted.touchedFiles,
    commands: extracted.commands,
  };
}
