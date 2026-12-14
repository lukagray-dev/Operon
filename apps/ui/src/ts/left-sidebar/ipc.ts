/**
 * Left Sidebar JSON-RPC 2.0 adapter (`apps/ui/src/ts/left-sidebar/ipc.ts`).
 *
 * Every backend call flows exclusively through `getRpc()` from `../shared/rpc.js`
 * so the exact same code runs against `mockTransport.ts` (`?mock=1`) and the
 * real `operon-bridge` Rust daemon across Desktop, Mobile, VS Code, and Chrome.
 */

import { buildGoogleSignInParams, type GoogleSignInOverrides } from "../shared/authError.js";
import { getRpc } from "../shared/rpc.js";
import { appState } from "../shared/state.js";
import type {
  AuthStatusResult,
  RpcOkResult,
  SessionCreateResult,
  SessionListResult,
  SessionMode,
  SessionSummary,
} from "../shared/types.js";

/** Loads all non-archived sessions (optionally filtered by mode and search query). */
export async function listSessionsIpc(
  mode?: SessionMode,
  query?: string,
): Promise<SessionSummary[]> {
  const params: Record<string, unknown> = {};
  if (mode) {
    params.mode = mode;
  }
  if (query && query.trim()) {
    params.query = query.trim();
  }
  const result = await getRpc().call<SessionListResult>("session.list", params);
  return result.sessions;
}

/** Creates a new session in the given `mode` and optional project `workspaceDir`. */
export async function createSessionIpc(
  mode: SessionMode,
  workspaceDir: string | null = null,
  title?: string,
): Promise<SessionSummary> {
  const params: Record<string, unknown> = {
    mode,
    workspace_dir: mode === "research" ? null : workspaceDir,
    host: appState.getHostKind(),
  };
  if (title && title.trim()) {
    params.title = title.trim();
  }
  const result = await getRpc().call<SessionCreateResult>("session.create", params);
  appState.setAutoApprove(appState.getBehaviorPreferences().globalAutoApproveDefault);
  return result.session;
}

/** Renames an existing session in `~/.operon/index.json`. */
export async function renameSessionIpc(sessionId: string, title: string): Promise<SessionSummary> {
  const result = await getRpc().call<SessionCreateResult>("session.rename", {
    session_id: sessionId,
    title,
  });
  return result.session;
}

/** Pins or unpins a session in `~/.operon/index.json`. */
export async function pinSessionIpc(sessionId: string, pinned: boolean): Promise<SessionSummary> {
  const result = await getRpc().call<SessionCreateResult>("session.pin", {
    session_id: sessionId,
    pinned,
  });
  return result.session;
}

/** Moves a Work session between standalone (`null`) and a project `workspaceDir`. */
export async function moveSessionIpc(
  sessionId: string,
  workspaceDir: string | null,
): Promise<SessionSummary> {
  const result = await getRpc().call<SessionCreateResult>("session.move", {
    session_id: sessionId,
    workspace_dir: workspaceDir,
  });
  return result.session;
}

/** Forks a new sibling session from an existing conversation. */
export async function forkSessionIpc(sessionId: string): Promise<SessionSummary> {
  const result = await getRpc().call<SessionCreateResult>("session.fork", {
    session_id: sessionId,
  });
  return result.session;
}

/** Permanently deletes a session bundle and removes it from `index.json`. */
export async function deleteSessionIpc(sessionId: string): Promise<void> {
  await getRpc().call<RpcOkResult>("session.delete", {
    session_id: sessionId,
  });
}

/** Queries the current Google OAuth sign-in state and cached profile metadata. */
export async function getAuthStatusIpc(): Promise<AuthStatusResult> {
  return getRpc().call<AuthStatusResult>("auth.status");
}

/** Initiates Google Sign-In/Up (or activates dummy signed-in profile in `?mock=1`). */
export async function signInGoogleIpc(overrides?: GoogleSignInOverrides): Promise<AuthStatusResult> {
  return getRpc().call<AuthStatusResult>("auth.signin", buildGoogleSignInParams(overrides));
}

/** Signs out of the connected Google account and clears cached session tokens. */
export async function signOutGoogleIpc(): Promise<AuthStatusResult> {
  return getRpc().call<AuthStatusResult>("auth.signout");
}
