/**
 * JSON-RPC 2.0 adapter for Role-Isolated Markdown Memory (`memory/ipc.ts`).
 */

import { getRpc } from "../../../shared/rpc.js";
import type { MemoryFileContent, MemoryFileEntry, SessionRole } from "../../../shared/types.js";

export function listMemoryFilesIpc(
  role: SessionRole,
): Promise<{ role: SessionRole; files: MemoryFileEntry[] }> {
  return getRpc().call<{ role: SessionRole; files: MemoryFileEntry[] }>("settings.memory_list", {
    role,
  });
}

export function readMemoryFileIpc(role: SessionRole, filename: string): Promise<MemoryFileContent> {
  return getRpc().call<MemoryFileContent>("settings.memory_read", { role, filename });
}

export function writeMemoryFileIpc(
  role: SessionRole,
  filename: string,
  content: string,
): Promise<{ ok: boolean; file: MemoryFileEntry }> {
  return getRpc().call<{ ok: boolean; file: MemoryFileEntry }>("settings.memory_write", {
    role,
    filename,
    content,
  });
}

export function deleteMemoryFileIpc(role: SessionRole, filename: string): Promise<{ ok: boolean }> {
  return getRpc().call<{ ok: boolean }>("settings.memory_delete", { role, filename });
}
