/**
 * JSON-RPC 2.0 wrappers for the Explorer Left Sidebar
 * (`apps/ui/src/ts/right-sidebar/main-content/explorer/exp-sidebar/ipc.ts`).
 *
 * Strictly routes through the shared `getRpc()` singleton (`docs/UI-ARCHITECTURE-AND-MOCKING.md`).
 */

import { getRpc } from "../../../../shared/rpc.js";
import type { WorkspaceEntryDto } from "./types.js";

/** Fetches workspace directories and files via `workspace.list_entries`. */
export async function fetchWorkspaceTreeEntriesIpc(
  workspaceDir: string,
): Promise<WorkspaceEntryDto[]> {
  const [dirsRes, filesRes] = await Promise.all([
    getRpc().call<{ entries: WorkspaceEntryDto[] }>("workspace.list_entries", {
      workspace_dir: workspaceDir,
      kind: "directories",
      query: "",
      limit: 500,
    }),
    getRpc().call<{ entries: WorkspaceEntryDto[] }>("workspace.list_entries", {
      workspace_dir: workspaceDir,
      kind: "files",
      query: "",
      limit: 1000,
    }),
  ]);

  const combined: WorkspaceEntryDto[] = [];
  if (Array.isArray(dirsRes.entries)) {
    combined.push(...dirsRes.entries);
  }
  if (Array.isArray(filesRes.entries)) {
    combined.push(...filesRes.entries);
  }
  return combined;
}
