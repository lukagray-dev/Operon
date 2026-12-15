/**
 * JSON-RPC 2.0 wrappers for the Explorer Left Sidebar
 * (`apps/ui/src/ts/right-sidebar/main-content/explorer/exp-sidebar/ipc.ts`).
 *
 * Strictly routes through the shared `getRpc()` singleton (`docs/UI-ARCHITECTURE-AND-MOCKING.md`).
 */

import { getRpc } from "../../../../shared/rpc.js";
import type { WorkspaceEntryDto } from "./types.js";

/** Page immediate children independently of the composer lookup limits. */
export async function fetchWorkspaceTreeEntriesIpc(
  session_id: string,
  path: string,
  current: () => boolean,
): Promise<WorkspaceEntryDto[]> {
  const entries: WorkspaceEntryDto[] = [];
  let offset = 0;
  while (current()) {
    const page = await getRpc().call<{ entries: WorkspaceEntryDto[]; next_offset: number | null }>(
      "viewer.list_directory",
      { session_id, path, offset },
    );
    entries.push(...page.entries);
    if (page.next_offset == null) break;
    if (page.next_offset <= offset) throw new Error("Invalid directory page");
    offset = page.next_offset;
  }
  return entries;
}
