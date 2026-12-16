/**
 * JSON-RPC 2.0 Transport Adapters for the Right Sidebar Review Panel
 * (`apps/ui/src/ts/right-sidebar/main-content/review/ipc.ts`).
 *
 * Reads and commits use the same session-bound viewer namespace.
 */

import { getRpc } from "../../../shared/rpc.js";

export interface GitCommitResult {
  ok: boolean;
  commit_sha: string;
  branch: string;
  summary: string;
}

/** Submits a Git commit through the shared JSON-RPC client. */
export async function commitReviewChangesIpc(params: {
  sessionId: string;
  branch: string;
  message: string;
  includeUnstaged: boolean;
}): Promise<GitCommitResult> {
  return getRpc().call<GitCommitResult>("viewer.git_commit", {
    session_id: params.sessionId,
    branch: params.branch,
    message: params.message,
    include_unstaged: params.includeUnstaged,
  });
}

/** Listings are metadata-only. Fetch version pairs only for the visible file. */
export interface ChangeEntry {
  path: string;
  resolved_path?: string;
  status?: string;
  staged?: boolean;
}
export interface DiffReply {
  sections: { title: string; before: string; after: string }[];
  notice?: string;
}
export function listChanges(session_id: string, agent: boolean) {
  return getRpc().call<{ files: ChangeEntry[]; commit_branch?: string | null }>(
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
