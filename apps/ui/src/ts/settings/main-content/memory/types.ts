/**
 * Pure filename & formatting helpers for Persistent Markdown Memory Settings
 * (`memory/types.ts`).
 */

import type { MemoryFileEntry } from "../../../shared/types.js";

export type MemoryEditorViewMode = "preview" | "raw";

export interface MemoryPanelState {
  files: MemoryFileEntry[];
  selectedFilename: string | null;
  loadedContent: string;
  draftContent: string;
  viewMode: MemoryEditorViewMode;
  searchQuery: string;
  loading: boolean;
  saving: boolean;
  statusMessage: string;
}

/**
 * Validates and normalizes a new `<topic>.md` filename for `memory_write`.
 * Rejects path traversal (`..`, `/`, `\`) and ensures a `.md` extension.
 */
export function normalizeMemoryTopicFilename(raw: string): string | null {
  const trimmed = raw.trim();
  if (!trimmed || trimmed.includes("..") || trimmed.includes("/") || trimmed.includes("\\")) {
    return null;
  }
  const withExt = trimmed.toLowerCase().endsWith(".md") ? trimmed : `${trimmed}.md`;
  if (withExt.length <= 3) {
    return null;
  }
  return withExt;
}

export function formatMemoryFileSize(bytes: number): string {
  if (bytes < 1024) return `${bytes} B`;
  return `${(bytes / 1024).toFixed(1)} KB`;
}
