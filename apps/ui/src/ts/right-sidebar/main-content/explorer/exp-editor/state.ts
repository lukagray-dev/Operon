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

/** Rust joins the returned lines with LF and omits the final line terminator. */
export async function sliceDigest(text: string): Promise<string> {
  const hash = await crypto.subtle.digest("SHA-256", new TextEncoder().encode(text));
  return Array.from(new Uint8Array(hash), (byte) => byte.toString(16).padStart(2, "0")).join("");
}
export async function verifiedLines(
  text: string,
  ranges: readonly import("../../../../shared/types.js").ReadRange[],
) {
  const lines = text.split(/\r?\n/);
  if (lines.at(-1) === "") lines.pop();
  const highlight = new Set<number>();
  let changed = false;
  for (const { start, end, sha256 } of ranges) {
    if (end === 0 && lines.length === 0) continue;
    if (
      start < 1 ||
      end < start ||
      end > lines.length ||
      (await sliceDigest(lines.slice(start - 1, end).join("\n"))) !== sha256
    ) {
      changed = true;
      continue;
    }
    for (let line = start; line <= end; line++) highlight.add(line);
  }
  return { highlight, changed };
}
