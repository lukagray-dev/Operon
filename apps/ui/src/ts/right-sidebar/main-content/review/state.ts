/**
 * Pure State Manager & Myers Full-File Diff Extractor for the Review Panel
 * (`apps/ui/src/ts/right-sidebar/main-content/review/state.ts`).
 *
 * Kept 100% DOM-free so file-tree filtering, full-file red/green diff computation,
 * scope switching (`Uncommitted` vs `Agent Edits`), and Commit modal lifecycle
 * can be unit-tested in Node.
 */

import {
  detectLanguageFromPath,
  myersDiffLines,
} from "../../../main-content/messages/asistant/work-group/diff-utils.js";
import type { UiConversationItem } from "../../../main-content/messages/shared/types.js";
import { splitFileAndDirectory } from "../../state.js";
import type {
  ReviewDiffLine,
  ReviewDisplayModel,
  ReviewFileBadge,
  ReviewFileChange,
  ReviewScope,
} from "./types.js";

import { appState } from "../../../shared/state.js";
import { localPath } from "../../../main-content/messages/asistant/work-group/file-activity.js";
import { listChanges, fetchDiff, type ChangeEntry, type DiffReply } from "./ipc.js";
type ReviewListener = () => void;

interface FileEditAccum {
  path: string;
  baselineText: string | null;
  latestText: string;
  badge: ReviewFileBadge;
  editedByAgent: boolean;
}

function normalizePath(rawPath: string): string {
  return rawPath
    .trim()
    .replace(/\\/g, "/")
    .replace(/^\/+/, "")
    .replace(/#\d+.*$/, "");
}

function parseArgs(raw: string): Record<string, unknown> {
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

function buildFullFileDiffLines(
  baselineText: string | null,
  latestText: string,
): { lines: ReviewDiffLine[]; insertions: number; deletions: number } {
  const newLines = latestText.length > 0 ? latestText.split(/\r?\n/) : [];

  // Brand new / untracked file: render every line in green (`add`).
  if (baselineText === null) {
    return {
      lines: newLines.map((content, idx) => ({
        type: "add",
        oldLineNum: null,
        newLineNum: idx + 1,
        content,
      })),
      insertions: newLines.length,
      deletions: 0,
    };
  }

  const oldLines = baselineText.length > 0 ? baselineText.split(/\r?\n/) : [];
  const ops = myersDiffLines(oldLines, newLines);
  const lines: ReviewDiffLine[] = [];
  let oldNum = 1;
  let newNum = 1;
  let insertions = 0;
  let deletions = 0;

  for (const op of ops) {
    if (op.type === "equal") {
      lines.push({
        type: "context",
        oldLineNum: oldNum++,
        newLineNum: newNum++,
        content: op.text,
      });
    } else if (op.type === "delete") {
      lines.push({
        type: "del",
        oldLineNum: oldNum++,
        newLineNum: null,
        content: op.text,
      });
      deletions += 1;
    } else {
      lines.push({
        type: "add",
        oldLineNum: null,
        newLineNum: newNum++,
        content: op.text,
      });
      insertions += 1;
    }
  }

  return { lines, insertions, deletions };
}

/**
 * Extracts modified and created files from session transcript tool calls and builds
 * full-file Myers diff lines (`add` / `del` / `context`) per edited path.
 */
export function extractReviewChangesFromMessages(
  items: readonly UiConversationItem[],
): ReviewFileChange[] {
  const byPath = new Map<string, FileEditAccum>();

  const recordMutation = (
    rawPath: string,
    opts: {
      baseline: string | null;
      updated: string;
      badge: ReviewFileBadge;
      editedByAgent: boolean;
    },
  ) => {
    const clean = normalizePath(rawPath);
    if (!clean) return;
    const key = clean.toLowerCase();
    const existing = byPath.get(key);
    if (!existing) {
      byPath.set(key, {
        path: clean,
        baselineText: opts.baseline,
        latestText: opts.updated,
        badge: opts.badge,
        editedByAgent: opts.editedByAgent,
      });
      return;
    }
    if (existing.baselineText === null && opts.baseline !== null) {
      existing.baselineText = opts.baseline;
    }
    existing.latestText = opts.updated;
    if (existing.badge === "U" && opts.badge !== "U") {
      existing.badge = opts.badge;
    }
    existing.editedByAgent = existing.editedByAgent || opts.editedByAgent;
  };

  for (const item of items) {
    if (item.kind !== "assistant") continue;
    for (const block of item.blocks) {
      if (block.kind !== "work_group") continue;
      for (const wg of block.data.items) {
        if (wg.kind !== "tool") continue;
        const args = parseArgs(wg.tool_args);
        const toolName = wg.tool_name;

        if (toolName === "edit_file" || toolName === "modify_file" || toolName === "multi_edit") {
          const singlePath = String(args.path ?? args.file ?? args.file_path ?? "");
          if (singlePath && Array.isArray(args.edits) && args.edits.length > 0) {
            const firstHunk = args.edits[0] as Record<string, unknown>;
            const lastHunk = args.edits[args.edits.length - 1] as Record<string, unknown>;
            if (
              typeof firstHunk?.new_string === "string" ||
              typeof lastHunk?.new_string === "string"
            ) {
              recordMutation(singlePath, {
                baseline: (args.edits as Array<Record<string, unknown>>)
                  .map((h) => String(h.old_string ?? ""))
                  .join("\n...\n"),
                updated: (args.edits as Array<Record<string, unknown>>)
                  .map((h) => String(h.new_string ?? ""))
                  .join("\n...\n"),
                badge: "M",
                editedByAgent: true,
              });
            }
          } else if (singlePath && typeof args.new_string === "string") {
            recordMutation(singlePath, {
              baseline: typeof args.old_string === "string" ? args.old_string : "",
              updated: args.new_string,
              badge: "M",
              editedByAgent: true,
            });
          } else if (singlePath && typeof args.content === "string") {
            recordMutation(singlePath, {
              baseline: typeof args.old_string === "string" ? args.old_string : "",
              updated: args.content,
              badge: "M",
              editedByAgent: true,
            });
          }

          if (Array.isArray(args.operations)) {
            for (const op of args.operations as Array<Record<string, unknown>>) {
              const opPath = String(op?.path ?? op?.file ?? "");
              if (!opPath) continue;
              if (typeof op.new_string === "string") {
                recordMutation(opPath, {
                  baseline: typeof op.old_string === "string" ? op.old_string : "",
                  updated: op.new_string,
                  badge: "M",
                  editedByAgent: true,
                });
              } else if (typeof op.content === "string") {
                recordMutation(opPath, {
                  baseline: null,
                  updated: op.content,
                  badge: op.mode === "create" ? "U" : "M",
                  editedByAgent: true,
                });
              }
            }
          }
        } else if (toolName === "write_file" || toolName === "create_plan") {
          const singlePath = String(args.path ?? args.file ?? args.file_path ?? "");
          const content =
            typeof args.content === "string"
              ? args.content
              : typeof args.plan === "string"
                ? args.plan
                : null;
          if (singlePath && content !== null) {
            const isNew =
              args.mode === "create" ||
              (toolName === "write_file" &&
                args.overwrite !== true &&
                args.append !== true &&
                args.mode !== "overwrite" &&
                args.mode !== "append") ||
              toolName === "create_plan";
            recordMutation(singlePath, {
              baseline: isNew ? null : "",
              updated: content,
              badge: isNew ? "U" : "M",
              editedByAgent: true,
            });
          }
        }
      }
    }
  }

  const results: ReviewFileChange[] = [];
  for (const entry of byPath.values()) {
    const split = splitFileAndDirectory(entry.path);
    const diff = buildFullFileDiffLines(entry.baselineText, entry.latestText);
    results.push({
      path: entry.path,
      fileName: split.fileName || entry.path,
      dirPath: split.dirPath,
      badge: entry.badge,
      language: detectLanguageFromPath(entry.path),
      insertions: diff.insertions,
      deletions: diff.deletions,
      lines: diff.lines,
      editedByAgent: entry.editedByAgent,
    });
  }

  return results.sort((a, b) => a.path.localeCompare(b.path));
}

const badges: Record<string, ReviewFileBadge> = {
  modified: "M",
  added: "A",
  deleted: "D",
  renamed: "R",
  untracked: "U",
  conflicted: "C",
};
function fileMetadata(entry: ChangeEntry, agent: boolean): ReviewFileChange {
  const path = localPath(entry.resolved_path ?? entry.path, appState.getActiveWorkspaceDir());
  return {
    path,
    ...splitFileAndDirectory(path),
    sourcePath: entry.resolved_path ?? entry.path,
    status: entry.status,
    staged: entry.staged,
    badge: badges[entry.status ?? ""] ?? "M",
    language: detectLanguageFromPath(path),
    insertions: 0,
    deletions: 0,
    lines: [],
    editedByAgent: agent,
  };
}

/** Restart the line gutters for each independent version pair. */
export function renderableDiff(reply: DiffReply) {
  const lines: ReviewDiffLine[] = [];
  const headings = new Map<number, string>();
  let insertions = 0,
    deletions = 0;
  for (const section of reply.sections) {
    if (section.before === section.after) continue;
    if (
      lines.length +
        (section.before.match(/\n/g)?.length ?? 0) +
        (section.after.match(/\n/g)?.length ?? 0) >
      50000
    )
      throw new Error("This comparison exceeds the preview limit.");
    const diff = buildFullFileDiffLines(section.before, section.after);
    headings.set(lines.length, section.title);
    lines.push(...diff.lines);
    insertions += diff.insertions;
    deletions += diff.deletions;
  }
  return {
    lines,
    headings,
    insertions,
    deletions,
    notice: reply.notice ?? (!lines.length ? "No net text changes." : undefined),
  };
}

class ReviewStateManager {
  private liveFiles?: ReviewFileChange[];
  private generation = 0;
  private requested?: ChangeEntry;
  private viewerMessage?: string;
  private displayed?: ReviewFileChange;
  private selectionVersion = 0;
  private pendingKey?: string;
  private liveCommitBranch: string | null = null;
  private commitRequest?: symbol;

  public openAgentFile(path: string, resolved_path?: string) {
    this.scope = "agent_edits";
    this.searchQuery = "";
    this.selectedFilePath = path;
    this.requested = { path, resolved_path };
    this.collapsedDirs.clear();
    this.refresh();
  }

  /** Generation checks protect both scope switches and session resets. */
  public refresh(force = false) {
    if (appState.getEffectiveHostKind() !== "desktop") return;
    const session = appState.getActiveSessionId();
    const agent = this.scope === "agent_edits";
    const key = JSON.stringify([session, agent, this.requested]);
    if (!force && this.pendingKey === key) return;
    this.pendingKey = key;
    const generation = ++this.generation;
    this.displayed = undefined;
    this.liveFiles = [];
    this.liveCommitBranch = null;
    this.viewerMessage = session ? "Loading changes..." : "Open a Work session to review changes.";
    this.notify();
    if (!session) return;
    void listChanges(session, agent)
      .then(({ files, commit_branch }) => {
        if (generation !== this.generation) return;
        this.liveFiles = files.map((entry) => fileMetadata(entry, agent));
        this.liveCommitBranch = commit_branch ?? null;
        // A legacy result may have no saved snapshots. Keep the requested path
        // visible so opening its row can never select an unrelated file.
        if (
          agent &&
          this.requested &&
          !this.liveFiles.some((f) => f.path === this.requested?.path)
        ) {
          this.liveFiles.unshift(fileMetadata(this.requested, true));
        }
        this.viewerMessage = undefined;
        this.pendingKey = undefined;
        this.loadSelection();
      })
      .catch((error) => {
        if (generation !== this.generation) return;
        this.pendingKey = undefined;
        this.viewerMessage = String(error);
        this.notify();
      });
  }

  private loadSelection() {
    const session = appState.getActiveSessionId();
    const file = this.buildDisplayModel([]).selectedFile;
    if (!session || !file || !this.liveFiles || this.displayed === file) {
      this.notify();
      return;
    }
    this.displayed = file;
    const version = ++this.selectionVersion;
    const generation = this.generation;
    file.notice = "Loading comparison...";
    this.notify();
    void fetchDiff(session, this.scope === "agent_edits", file.sourcePath ?? file.path)
      .then((reply) => {
        if (
          generation !== this.generation ||
          this.selectionVersion !== version ||
          this.displayed !== file
        )
          return;
        Object.assign(file, renderableDiff(reply));
        this.notify();
      })
      .catch((error) => {
        if (
          generation !== this.generation ||
          this.selectionVersion !== version ||
          this.displayed !== file
        )
          return;
        file.notice = String(error);
        this.notify();
      });
  }

  private scope: ReviewScope = "uncommitted";
  private selectedFilePath: string | null = null;
  private sidebarOpen = true;
  private sidebarWidthPx = 228;
  private searchOpen = false;
  private searchQuery = "";
  private readonly collapsedDirs = new Set<string>();
  private commitModalOpen = false;
  private commitIncludeUnstaged = true;
  private commitMessage = "";
  private commitBranch = "No repo";
  private lastCommitStatus: string | null = null;
  private readonly listeners = new Set<ReviewListener>();

  public getScope(): ReviewScope {
    return this.scope;
  }

  public setScope(scope: ReviewScope): void {
    if (this.scope === scope) {
      return;
    }
    this.scope = scope;
    this.requested = undefined;
    this.selectedFilePath = null;
    if (this.liveFiles) this.refresh();
    else this.notify();
  }

  public selectFile(filePath: string | null): void {
    const clean = filePath;
    if (this.selectedFilePath === clean) {
      return;
    }
    this.selectedFilePath = clean;
    this.requested = undefined;
    this.loadSelection();
  }

  public isSidebarOpen(): boolean {
    return this.sidebarOpen;
  }

  public toggleSidebar(): boolean {
    this.sidebarOpen = !this.sidebarOpen;
    this.notify();
    return this.sidebarOpen;
  }

  public getSidebarWidthPx(): number {
    return this.sidebarWidthPx;
  }

  public setSidebarWidthPx(widthPx: number): void {
    const clamped = Math.max(150, Math.min(360, Math.round(widthPx)));
    if (this.sidebarWidthPx === clamped) {
      return;
    }
    this.sidebarWidthPx = clamped;
    this.notify();
  }

  public toggleSearch(): boolean {
    this.searchOpen = !this.searchOpen;
    if (!this.searchOpen) {
      this.searchQuery = "";
    }
    this.loadSelection();
    return this.searchOpen;
  }

  public setSearchQuery(query: string): void {
    if (this.searchQuery === query) {
      return;
    }
    this.searchQuery = query;
    this.loadSelection();
  }

  public isDirCollapsed(dirPath: string): boolean {
    return this.collapsedDirs.has(normalizePath(dirPath));
  }

  public toggleDirCollapsed(dirPath: string): boolean {
    const norm = normalizePath(dirPath);
    if (this.collapsedDirs.has(norm)) {
      this.collapsedDirs.delete(norm);
    } else {
      this.collapsedDirs.add(norm);
    }
    this.notify();
    return this.collapsedDirs.has(norm);
  }

  public collapseAllDirs(dirPaths: readonly string[]): void {
    let changed = false;
    for (const dir of dirPaths) {
      const norm = normalizePath(dir);
      if (norm && !this.collapsedDirs.has(norm)) {
        this.collapsedDirs.add(norm);
        changed = true;
      }
    }
    if (changed) {
      this.notify();
    }
  }

  public openCommitModal(branch?: string | null): void {
    if (this.commitRequest) return;
    this.commitModalOpen = true;
    this.commitBranch = branch?.trim() || this.liveCommitBranch || "No repo";
    this.lastCommitStatus = null;
    this.notify();
  }

  public closeCommitModal(): void {
    if (!this.commitModalOpen || this.commitRequest) {
      return;
    }
    this.commitModalOpen = false;
    this.notify();
  }

  public setCommitIncludeUnstaged(include: boolean): void {
    if (this.commitIncludeUnstaged === include) {
      return;
    }
    this.commitIncludeUnstaged = include;
    this.notify();
  }

  public setCommitMessage(message: string): void {
    // The textarea updates its submit button locally while the user types.
    this.commitMessage = message;
  }

  /** Reject duplicate submissions and ignore replies from a previous session. */
  public beginCommit(): symbol | undefined {
    if (!this.commitModalOpen || this.commitRequest) return;
    const token = Symbol();
    this.commitRequest = token;
    this.lastCommitStatus = null;
    this.notify();
    return token;
  }

  public finishCommit(opts: { statusMessage: string; succeeded: boolean }, token?: symbol): void {
    if (this.commitRequest !== token) return;
    this.commitRequest = undefined;
    this.lastCommitStatus = opts.statusMessage;
    if (opts.succeeded) {
      this.commitModalOpen = false;
      this.commitMessage = "";
    }
    if (token) this.refresh(true);
    else this.notify();
  }

  public clearCommitStatus(): void {
    if (this.lastCommitStatus === null) {
      return;
    }
    this.lastCommitStatus = null;
    this.notify();
  }

  public reset(): void {
    this.generation++;
    this.liveFiles = undefined;
    this.liveCommitBranch = null;
    this.commitRequest = undefined;
    this.requested = undefined;
    this.pendingKey = undefined;
    this.viewerMessage = undefined;
    this.displayed = undefined;
    this.scope = "uncommitted";
    this.selectedFilePath = null;
    this.sidebarOpen = true;
    this.searchOpen = false;
    this.searchQuery = "";
    this.collapsedDirs.clear();
    this.commitModalOpen = false;
    this.commitIncludeUnstaged = true;
    this.commitMessage = "";
    this.lastCommitStatus = null;
    this.notify();
  }

  public buildDisplayModel(items: readonly UiConversationItem[]): ReviewDisplayModel {
    const allChanges = this.liveFiles ?? extractReviewChangesFromMessages(items);
    const scopedFiles =
      this.scope === "agent_edits" ? allChanges.filter((f) => f.editedByAgent) : allChanges;

    const query = this.searchQuery.trim().toLowerCase();
    const visibleFiles = query
      ? scopedFiles.filter(
          (f) => f.path.toLowerCase().includes(query) || f.fileName.toLowerCase().includes(query),
        )
      : scopedFiles;

    let selectedFile: ReviewFileChange | null = null;
    if (visibleFiles.length > 0) {
      selectedFile =
        (this.selectedFilePath
          ? visibleFiles.find((f) => f.path === this.selectedFilePath)
          : null) ?? visibleFiles[0];
    }

    let totalInsertions = 0;
    let totalDeletions = 0;
    for (const file of this.liveFiles ? (selectedFile ? [selectedFile] : []) : scopedFiles) {
      totalInsertions += file.insertions;
      totalDeletions += file.deletions;
    }

    return {
      scope: this.scope,
      viewerMessage: this.viewerMessage,
      files: visibleFiles,
      allScopeFilesCount: scopedFiles.length,
      selectedFile,
      totalInsertions,
      totalDeletions,
      sidebarOpen: this.sidebarOpen,
      sidebarWidthPx: this.sidebarWidthPx,
      searchOpen: this.searchOpen,
      searchQuery: this.searchQuery,
      commitModalOpen: this.commitModalOpen,
      commitIncludeUnstaged: this.commitIncludeUnstaged,
      commitMessage: this.commitMessage,
      commitBranch: this.commitBranch,
      liveCommitBranch: this.liveCommitBranch,
      stagedFilesCount: scopedFiles.filter((file) => file.staged).length,
      commitPending: Boolean(this.commitRequest),
      lastCommitStatus: this.lastCommitStatus,
    };
  }

  public subscribe(listener: ReviewListener): () => void {
    this.listeners.add(listener);
    return () => {
      this.listeners.delete(listener);
    };
  }

  private notify(): void {
    for (const listener of this.listeners) {
      listener();
    }
  }
}

export const reviewState = new ReviewStateManager();
