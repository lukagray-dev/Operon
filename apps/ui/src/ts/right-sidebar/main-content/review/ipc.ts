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
