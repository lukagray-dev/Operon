/**
 * Pure transcript-backed file preview resolver for the Explorer Editor
 * (`apps/ui/src/ts/right-sidebar/main-content/explorer/exp-editor/state.ts`).
 *
 * Kept 100% DOM-free for Node unit tests.
 */

import { detectLanguageFromPath } from "../../../../main-content/messages/asistant/work-group/diff-utils.js";
import type { UiConversationItem } from "../../../../main-content/messages/shared/types.js";
import type { ExplorerEditorPreview } from "./types.js";

function normalizeCmp(raw: string): string {
  return raw.trim().replace(/\\/g, "/").replace(/^\.\//, "").toLowerCase();
}

/**
 * Extracts previewable file content from the current session transcript when
 * `create_plan`, `write_file`, or `edit_file` operated on `filePath`
 * (used until live disk-read RPC is wired in the backend integration phase).
 */
export function extractFileContentFromSession(
  items: readonly UiConversationItem[],
  filePath: string,
): ExplorerEditorPreview | null {
  const target = normalizeCmp(filePath);
  if (!target) {
    return null;
  }

  let latestContent: string | null = null;

  for (const item of items) {
    if (item.kind !== "assistant") continue;
    for (const block of item.blocks) {
      if (block.kind !== "work_group") continue;
      for (const wg of block.data.items) {
        if (wg.kind !== "tool") continue;
        let args: Record<string, unknown> = {};
        try {
          const parsed = JSON.parse(wg.tool_args || "{}") as unknown;
          if (parsed && typeof parsed === "object" && !Array.isArray(parsed)) {
            args = parsed as Record<string, unknown>;
          }
        } catch {
          continue;
        }

        const singlePath = String(args.path ?? args.file ?? args.file_path ?? "");
        if (singlePath && normalizeCmp(singlePath) === target) {
          if (typeof args.content === "string") {
            latestContent = args.content;
          } else if (typeof args.new_string === "string") {
            latestContent = args.new_string;
          }
        }

        if (Array.isArray(args.operations)) {
          for (const op of args.operations as Array<Record<string, unknown>>) {
            const opPath = String(op?.path ?? op?.file ?? "");
            if (opPath && normalizeCmp(opPath) === target) {
              if (typeof op.content === "string") {
                latestContent = op.content;
              } else if (typeof op.new_string === "string") {
                latestContent = op.new_string;
              }
            }
          }
        }
      }
    }
  }

  if (latestContent === null) {
    return null;
  }

  return {
    content: latestContent,
    language: detectLanguageFromPath(filePath),
    source: "session",
  };
}
