/**
 * Type definitions for the Right Sidebar Review Panel
 * (`apps/ui/src/ts/right-sidebar/main-content/review/types.ts`).
 */

/** Filter scope selector shown in the Review Second Topbar dropdown. */
export type ReviewScope = "uncommitted" | "agent_edits";

/** Git / session change classification badge shown in `rev-explorer`. */
export type ReviewFileBadge = "M" | "A" | "U" | "D" | "R" | "C";

/** Single rendered line in `rev-editor` (full file interleaved with red/green diff lines). */
export interface ReviewDiffLine {
  type: "context" | "add" | "del";
  oldLineNum: number | null;
  newLineNum: number | null;
  content: string;
}

/** Represents a single modified/created file tracked inside the Review panel. */
export interface ReviewFileChange {
  path: string;
  fileName: string;
  dirPath: string;
  badge: ReviewFileBadge;
  language: string;
  insertions: number;
  deletions: number;
  lines: ReviewDiffLine[];
  editedByAgent: boolean;
  sourcePath?: string;
  notice?: string;
  headings?: Map<number, string>;
  status?: string;
  staged?: boolean;
}

/** Pure, DOM-free view model for Review Explorer, Review Editor, Second Topbar, and Commit Modal. */
export interface ReviewDisplayModel {
  scope: ReviewScope;
  viewerMessage?: string;
  files: ReviewFileChange[];
  allScopeFilesCount: number;
  selectedFile: ReviewFileChange | null;
  totalInsertions: number;
  totalDeletions: number;
  sidebarOpen: boolean;
  sidebarWidthPx: number;
  searchOpen: boolean;
  searchQuery: string;
  commitModalOpen: boolean;
  commitIncludeUnstaged: boolean;
  commitMessage: string;
  commitBranch: string;
  liveCommitBranch: string | null;
  stagedFilesCount: number;
  commitPending: boolean;
  lastCommitStatus: string | null;
}
