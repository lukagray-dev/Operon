/**
 * Pure transcript-backed file preview resolver for the Explorer Editor
 * (`apps/ui/src/ts/right-sidebar/main-content/explorer/exp-editor/state.ts`).
 *
 * Kept 100% DOM-free for Node unit tests.
 */

import { detectLanguageFromPath } from "../../../../main-content/messages/asistant/work-group/diff-utils.js";
import type { UiConversationItem } from "../../../../main-content/messages/shared/types.js";
import type { ExplorerEditorPreview } from "./types.js";

export interface ExplorerDraft {
  path: string;
  revision: string;
  lineEnding: "\n" | "\r\n";
  saved: string;
  text: string;
  saving: boolean;
  status: string;
}

/** Retain unsaved buffers across tab changes. A clean file can be read again on reopen. */
export class ExplorerDraftStore {
  private readonly drafts = new Map<string, ExplorerDraft>();

  public get(key: string): ExplorerDraft | undefined {
    return this.drafts.get(key);
  }

  /** Return whether the tab indicator needs to change. */
  public update(key: string, draft: ExplorerDraft): boolean {
    const hadDraft = this.drafts.has(key);
    const hasDraft = draft.saving || draft.text !== draft.saved;
    if (hasDraft) this.drafts.set(key, draft);
    else this.drafts.delete(key);
    return hadDraft !== hasDraft;
  }

  public discard(key: string): boolean {
    const draft = this.get(key);
    return Boolean(draft && !draft.saving && this.drafts.delete(key));
  }
}

function normalizeCmp(raw: string): string {
  return raw.trim().replace(/\\/g, "/").replace(/^\.\//, "").toLowerCase();
}

/**
 * Extracts a transcript preview for hosts that do not read the workspace on disk.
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
          } else if (Array.isArray(args.edits) && args.edits.length > 0) {
            const snippets = (args.edits as Array<Record<string, unknown>>)
              .map((h) => (typeof h?.new_string === "string" ? h.new_string : ""))
              .filter(Boolean);
            if (snippets.length > 0) {
              latestContent = snippets.join("\n...\n");
            }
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
              } else if (Array.isArray(op.edits) && op.edits.length > 0) {
                const snippets = (op.edits as Array<Record<string, unknown>>)
                  .map((h) => (typeof h?.new_string === "string" ? h.new_string : ""))
                  .filter(Boolean);
                if (snippets.length > 0) {
                  latestContent = snippets.join("\n...\n");
                }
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

/** Textareas normalize newlines to LF. Keep uniform CRLF files in their original
 * format and leave mixed or legacy CR-only files in the highlighted viewer. */
export function editorLineEnding(text: string): "\n" | "\r\n" | null {
  const decoded = text.replace(/\r\n/g, "");
  if (decoded.includes("\r")) return null;
  if (!text.includes("\r\n")) return "\n";
  return decoded.includes("\n") ? null : "\r\n";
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
