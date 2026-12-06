/**
 * Main Content Topbar JSON-RPC 2.0 adapter (`apps/ui/src/ts/main-content/topbar/ipc.ts`).
 *
 * All communication goes exclusively through `getRpc()` (and reuses existing
 * `left-sidebar/ipc.ts` session helpers so zero RPC wrappers are duplicated).
 */

import { getRpc } from "../../shared/rpc.js";
import type {
  OpenInTarget,
  RpcOkResult,
  SessionBundle,
  SessionCreateResult,
  SessionGetResult,
  SessionSummary,
} from "../../shared/types.js";

export {
  createSessionIpc,
  deleteSessionIpc,
  forkSessionIpc,
  moveSessionIpc,
  pinSessionIpc,
  renameSessionIpc,
} from "../../left-sidebar/ipc.js";

/** Loads the full `SessionBundle` (`messages`, `sources`, `todos`) for `Copy as Markdown`. */
export async function getSessionBundleIpc(sessionId: string): Promise<SessionBundle> {
  const result = await getRpc().call<SessionGetResult>("session.get", {
    session_id: sessionId,
  });
  return result.session;
}

/** Marks a session as archived or unarchived in `~/.operon/index.json`. */
export async function archiveSessionIpc(
  sessionId: string,
  archived: boolean,
): Promise<SessionSummary> {
  const result = await getRpc().call<SessionCreateResult>("session.archive", {
    session_id: sessionId,
    archived,
  });
  return result.session;
}

/** Opens a new Desktop Operon window. */
export async function openNewWindowIpc(): Promise<void> {
  await getRpc().call<RpcOkResult>("window.new");
}

/** Launches an external application (`VS Code`, `Antigravity`, `File Explorer`, `Terminal`) for a workspace path. */
export async function openInAppIpc(target: OpenInTarget, workspacePath: string): Promise<void> {
  await getRpc().call<RpcOkResult>("shell.open_in", {
    target,
    path: workspacePath,
  });
}
