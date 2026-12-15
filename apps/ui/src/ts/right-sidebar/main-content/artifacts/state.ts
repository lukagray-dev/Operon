/**
 * Pure Artifact Document Resolver for the Right Sidebar Artifacts Viewer
 * (`apps/ui/src/ts/right-sidebar/main-content/artifacts/state.ts`).
 *
 * Extracts full Markdown content from session tool calls (`create_plan`, `write_file`,
 * `edit_file`) matching the requested artifact path or title, and computes clean
 * document metrics without touching the DOM.
 */

import type { UiConversationItem } from "../../../main-content/messages/shared/types.js";
import { extractSummaryItemsFromMessages } from "../../../main-content/summary-panel/state.js";
import { extractFileContentFromSession } from "../explorer/exp-editor/state.js";
import type { ArtifactDocumentKind, ArtifactDocumentModel } from "./types.js";

function inferKindFromPath(filePath: string, title: string): ArtifactDocumentKind {
  const lower = `${filePath} ${title}`.toLowerCase();
  if (lower.includes("walkthrough") || lower.includes("summary.md")) {
    return "walkthrough";
  }
  if (lower.includes("plan")) {
    return "plan";
  }
  return "document";
}

function parseToolArgs(raw: string): Record<string, unknown> {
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

function findMatchingPlanMarkdown(
  items: readonly UiConversationItem[],
  title: string,
): string | null {
  const needle = title.trim().toLowerCase();
  let matched: string | null = null;

  for (const item of items) {
    if (item.kind !== "assistant") continue;
    for (const block of item.blocks) {
      if (block.kind !== "work_group") continue;
      for (const wg of block.data.items) {
        if (wg.kind !== "tool" || wg.tool_name !== "create_plan") continue;
        const args = parseToolArgs(wg.tool_args);
        const toolTitle = String(args.title ?? "")
          .trim()
          .toLowerCase();
        const markdown =
          typeof args.content === "string"
            ? args.content
            : typeof args.plan === "string"
              ? args.plan
              : null;
        if (markdown && (!needle || toolTitle === needle || needle === "implementation plan")) {
          matched = markdown;
        }
      }
    }
  }

  return matched;
}

/** Resolves full Markdown and metadata for an opened Artifact tab. */
export function resolveArtifactDocument(
  items: readonly UiConversationItem[],
  opts: {
    title: string;
    filePath?: string;
  },
): ArtifactDocumentModel {
  const requestedPath = opts.filePath?.trim() ?? "";
  let resolvedPath = requestedPath;
  let resolvedTitle = opts.title.trim() || "Artifact";

  if (!resolvedPath) {
    const summary = extractSummaryItemsFromMessages(items);
    const byTitle = summary.artifacts.find(
      (a) => a.title.toLowerCase() === resolvedTitle.toLowerCase(),
    );
    const fallback = byTitle ?? summary.artifacts[0] ?? null;
    if (fallback) {
      resolvedPath = fallback.path;
      resolvedTitle = fallback.title;
    }
  }

  let markdownContent: string | null = null;
  if (resolvedPath) {
    markdownContent = extractFileContentFromSession(items, resolvedPath)?.content ?? null;
  }
  if (markdownContent === null) {
    markdownContent = findMatchingPlanMarkdown(items, resolvedTitle);
  }

  const trimmed = markdownContent?.trim() ?? "";
  const hasContent = trimmed.length > 0;
  const lineCount = hasContent ? trimmed.split(/\r?\n/).length : 0;
  const wordCount = hasContent ? trimmed.split(/\s+/).filter(Boolean).length : 0;
  const headingCount = hasContent
    ? trimmed.split(/\r?\n/).filter((line) => /^#{1,6}\s+/.test(line.trim())).length
    : 0;

  return {
    title: resolvedTitle,
    filePath: resolvedPath,
    kind: inferKindFromPath(resolvedPath, resolvedTitle),
    markdownContent: hasContent ? trimmed : null,
    lineCount,
    wordCount,
    headingCount,
    hasContent,
  };
}
