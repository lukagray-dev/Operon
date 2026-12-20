/**
 * Main Content Input Panel JSON-RPC 2.0 adapter (`apps/ui/src/ts/main-content/input/ipc.ts`).
 *
 * Routes every backend call through `getRpc()` and reuses session helpers from
 * `left-sidebar/ipc.ts` so zero duplicate RPC wrappers exist.
 */

import { getRpc } from "../../shared/rpc.js";
import type { McpSlashServer } from "./types.js";
import type {
  ProviderListResult,
  ProviderModelMetadataResult,
  RpcOkResult,
  SessionBundle,
  SessionCompactParams,
  SessionGetResult,
  SessionSendParams,
  SessionSendResult,
  WorkspaceBranchesResult,
  WorkspaceCheckoutResult,
} from "../../shared/types.js";

export { createSessionIpc, moveSessionIpc } from "../../left-sidebar/ipc.js";

/** The paired Work host supplies the catalog when running remotely. */
export async function listMcpServersIpc(): Promise<McpSlashServer[]> {
  const result = await getRpc().call<{ servers: McpSlashServer[] }>("mcp.list");
  return result.servers;
}

/** Fetches configured LLM providers, available models, and mode defaults. */
export async function listProvidersIpc(): Promise<ProviderListResult> {
  return getRpc().call<ProviderListResult>("provider.list");
}

/** Fetches live per-model metadata (e.g., `context_window`) when selecting a model. */
export async function fetchModelMetadataIpc(
  providerId: string,
  modelId: string,
): Promise<ProviderModelMetadataResult> {
  return getRpc().call<ProviderModelMetadataResult>("provider.model_metadata", {
    provider_id: providerId,
    model_id: modelId,
  });
}

/** Loads a session bundle to inspect its active context window token counts. */
export async function getSessionContextIpc(sessionId: string): Promise<SessionBundle> {
  const result = await getRpc().call<SessionGetResult>("session.get", {
    session_id: sessionId,
  });
  return result.session;
}

/** Lists Git branches for a local or remote project `workspaceDir`. */
export async function listWorkspaceBranchesIpc(
  workspaceDir: string,
): Promise<WorkspaceBranchesResult> {
  return getRpc().call<WorkspaceBranchesResult>("workspace.branches", {
    workspace_dir: workspaceDir,
  });
}

/** Checks out an existing or selected Git branch inside `workspaceDir`. */
export async function checkoutWorkspaceBranchIpc(
  workspaceDir: string,
  branch: string,
): Promise<WorkspaceCheckoutResult> {
  return getRpc().call<WorkspaceCheckoutResult>("workspace.checkout", {
    workspace_dir: workspaceDir,
    branch,
  });
}

/** Dispatches a user prompt (and optional attachments) to the active session. */
export async function sendSessionMessageIpc(params: SessionSendParams): Promise<SessionSendResult> {
  return getRpc().call<SessionSendResult>(
    "session.send",
    params as unknown as Record<string, unknown>,
  );
}

/** Triggers explicit manual context compaction on an idle session. */
export async function compactSessionIpc(params: SessionCompactParams): Promise<SessionSendResult> {
  return getRpc().call<SessionSendResult>(
    "session.compact",
    params as unknown as Record<string, unknown>,
  );
}

/** Reads recent rolling terminal output captured by the VS Code extension host. */
export async function readVsCodeTerminalRecentIpc(
  maxLines: number = 200,
): Promise<{ text: string; lineCount: number; shellIntegrationActive: boolean }> {
  return getRpc().call<{ text: string; lineCount: number; shellIntegrationActive: boolean }>(
    "terminal.read_recent",
    { max_lines: maxLines },
  );
}

/** Cancels an in-flight turn on the active session. */
export async function cancelSessionTurnIpc(sessionId: string): Promise<void> {
  await getRpc().call<RpcOkResult>("session.cancel", {
    session_id: sessionId,
  });
}

/** Lists workspace files, directories, or rule files for `@` mention autocomplete. */
export async function listWorkspaceEntriesIpc(
  workspaceDir: string | null,
  kind: "files" | "directories" | "rules",
  query: string = "",
  limit: number = 100,
): Promise<Array<{ path: string; kind: string }>> {
  const res = await getRpc().call<{ entries: Array<{ path: string; kind: string }> }>(
    "workspace.list_entries",
    {
      workspace_dir: workspaceDir,
      kind,
      query,
      limit,
    },
  );
  return Array.isArray(res.entries) ? res.entries : [];
}
