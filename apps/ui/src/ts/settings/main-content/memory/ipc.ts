/**
 * JSON-RPC 2.0 adapter for Persistent Markdown Memory (`memory/ipc.ts`).
 */

import { getRpc } from "../../../shared/rpc.js";
import type { MemoryFileContent, MemoryFileEntry } from "../../../shared/types.js";

export function listMemoryFilesIpc(): Promise<{ files: MemoryFileEntry[] }> {
  return getRpc().call<{ files: MemoryFileEntry[] }>("settings.memory_list", {});
}

export function readMemoryFileIpc(filename: string): Promise<MemoryFileContent> {
  return getRpc().call<MemoryFileContent>("settings.memory_read", { filename });
}

export function writeMemoryFileIpc(
  filename: string,
  content: string,
): Promise<{ ok: boolean; file: MemoryFileEntry }> {
  return getRpc().call<{ ok: boolean; file: MemoryFileEntry }>("settings.memory_write", {
    filename,
    content,
  });
}

export function deleteMemoryFileIpc(filename: string): Promise<{ ok: boolean }> {
  return getRpc().call<{ ok: boolean }>("settings.memory_delete", { filename });
}
