/** Both hosts receive the same inclusive read ranges. The extension verifies its own buffer. */
import { getRpc } from "../../../../shared/rpc.js";
import type { ReadRange } from "../../../../shared/types.js";
export interface FileTarget {
  session_id: string;
  path: string;
  call_id?: string;
  ranges: ReadRange[];
  storedExcerpt?: string;
}
export function readFile({ session_id, path, call_id }: FileTarget) {
  return getRpc().call<{ text: string; absolute_path: string; revision: string | null }>(
    "viewer.read_file",
    { session_id, path, call_id },
  );
}
export function saveFile(session_id: string, path: string, revision: string, text: string) {
  return getRpc().call<{ revision: string }>("viewer.save_file", {
    session_id,
    path,
    revision,
    text,
  });
}
export function openNative(target: FileTarget, read: boolean) {
  return getRpc().call(read ? "shell.open_file" : "shell.open_diff", { ...target });
}
