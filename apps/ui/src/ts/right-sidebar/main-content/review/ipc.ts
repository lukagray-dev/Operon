/**
 * JSON-RPC 2.0 Transport Adapters for the Right Sidebar Review Panel
 * (`apps/ui/src/ts/right-sidebar/main-content/review/ipc.ts`).
 *
 * Uses `getRpc()` exclusively for branch metadata (`workspace.branches`) and
 * Git commits (`git.commit`).
 */

import { getRpc } from "../../../shared/rpc.js";
import type { WorkspaceBranchesResult } from "../../../shared/types.js";

export interface GitCommitResult {
  ok: boolean;
  commit_sha: string;
  branch: string;
  summary: string;
}

/** Resolves Git branches for the active workspace via canonical `workspace.branches`. */
export async function fetchReviewBranchesIpc(
  workspaceDir: string,
): Promise<WorkspaceBranchesResult> {
  return getRpc().call<WorkspaceBranchesResult>("workspace.branches", {
    workspace_dir: workspaceDir,
  });
}

/** Submits a Git commit through the shared JSON-RPC client. */
export async function commitReviewChangesIpc(params: {
  workspaceDir: string | null;
  branch: string;
  message: string;
  includeUnstaged: boolean;
  fileCount: number;
}): Promise<GitCommitResult> {
  return getRpc().call<GitCommitResult>("git.commit", {
    workspace_dir: params.workspaceDir,
    branch: params.branch,
    message: params.message,
    include_unstaged: params.includeUnstaged,
    file_count: params.fileCount,
  });
}

/** Listings are metadata-only. Fetch version pairs only for the visible file. */
export interface ChangeEntry {
  path: string;
  resolved_path?: string;
  status?: string;
}
export interface DiffReply {
  sections: { title: string; before: string; after: string }[];
  notice?: string;
}
export function listChanges(session_id: string, agent: boolean) {
  return getRpc().call<{ files: ChangeEntry[] }>(
    agent ? "viewer.agent_changes" : "viewer.git_changes",
    { session_id },
  );
}
export function fetchDiff(session_id: string, agent: boolean, path: string) {
  return getRpc().call<DiffReply>(agent ? "viewer.agent_diff" : "viewer.git_diff", {
    session_id,
    path,
  });
}
