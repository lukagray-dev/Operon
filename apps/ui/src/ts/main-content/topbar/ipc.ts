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
  SessionGetResult,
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

/** Opens a new Desktop Operon window. */
export async function openNewWindowIpc(): Promise<void> {
  await getRpc().call<RpcOkResult>("window.new");
}

/** Invokes the native OS Share UI (e.g. Windows Share Sheet) for a conversation JSON file. */
export async function shareSessionFileIpc(
  filename: string,
  title: string,
  content: string,
): Promise<{ supported: boolean }> {
  return getRpc().call<{ supported: boolean }>("shell.share_file", {
    filename,
    title,
    content,
  });
}

/** Opens the native OS Save File dialog to export a conversation JSON file. */
export async function saveSessionFileIpc(
  filename: string,
  content: string,
): Promise<{ supported: boolean; saved?: boolean; path?: string | null }> {
  return getRpc().call<{ supported: boolean; saved?: boolean; path?: string | null }>(
    "shell.save_file",
    {
      filename,
      content,
    },
  );
}

/** Launches an external application (`VS Code`, `Antigravity`, `File Explorer`, `Terminal`) for a workspace path. */
export async function openInAppIpc(target: OpenInTarget, workspacePath: string): Promise<void> {
  await getRpc().call<RpcOkResult>("shell.open_in", {
    target,
    path: workspacePath,
  });
}
