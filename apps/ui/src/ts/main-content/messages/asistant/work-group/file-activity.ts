/** A timeline row is a view of one tool call. Keep the original call intact for
 * streaming updates, summary counts, permissions, and history serialization. */
import type { FileOutcome, ReadRange } from "../../../../shared/types.js";
import type { WorkGroupToolItem } from "./types.js";

export interface FileActivity {
  path: string;
  resolved?: string;
  read: boolean;
  ranges: ReadRange[];
  item: WorkGroupToolItem;
  diagnostic: string;
}
type Operation = { path?: string; file_path?: string; file?: string; mode?: string };
function requestedOperations(raw: string): Operation[] {
  try {
    let args = JSON.parse(raw);
    while (typeof args === "string") args = JSON.parse(args);
    if (Array.isArray(args.paths))
      return args.paths
        .filter((p: unknown) => typeof p === "string")
        .map((path: string) => ({ path }));
    return Array.isArray(args.operations)
      ? args.operations.filter((v: unknown) => v && typeof v === "object")
      : [args];
  } catch {
    return [];
  }
}

/** Convert a canonical Windows or POSIX target to the path used by workspace tabs. */
export function localPath(path: string, root: string | null): string {
  const normalized = path
    .replace(/\\/g, "/")
    .replace(/^\/\/\?\/UNC\//i, "//")
    .replace(/^\/\/\?\//, "")
    .replace(/^\.\//, "");
  if (!root) return normalized;
  const base = localPath(root, null).replace(/\/+$/, "") + "/";
  const windows = /^(?:[a-z]:\/|\/\/)/i.test(base);
  const inside = windows
    ? normalized.toLowerCase().startsWith(base.toLowerCase())
    : normalized.startsWith(base);
  return inside ? normalized.slice(base.length) : normalized;
}

export function fileActivities(tool: WorkGroupToolItem): FileActivity[] {
  const read = ["read_files", "read_file"].includes(tool.tool_name);
  if (!read && !["write_file", "edit_file"].includes(tool.tool_name)) return [];
  const ops = requestedOperations(tool.tool_args);
  const outcomes = tool.file_outcomes ?? [];
  const groups = new Map<string, { path: string; ops: Operation[]; results: FileOutcome[] }>();
  for (let i = 0; i < Math.max(ops.length, outcomes.length); i++) {
    const op = ops[i];
    const outcome = outcomes[i];
    const raw = outcome?.path ?? op?.path ?? op?.file_path ?? op?.file;
    if (typeof raw !== "string" || !raw) continue;
    const path = read && !outcome ? raw.replace(/#L?\d+(?:-L?(?:\d+|EOF)?)?$/i, "") : raw;
    const key = localPath(outcome?.resolved_path ?? path, null);
    const group = groups.get(key) ?? { path, ops: [], results: [] };
    if (op) group.ops.push({ ...op, path });
    if (outcome) group.results.push(outcome);
    groups.set(key, group);
  }
  const blocks = read ? tool.tool_result.split(/\n(?==== .*? \| (?:Line |Empty file|ERROR:))/) : [];
  return Array.from(groups.values(), ({ path, ops, results }) => {
    const success = results.some((r) => r.status !== "failed");
    const diagnostics = results.flatMap((r) => (r.diagnostic ? [r.diagnostic] : []));
    const excerpts = blocks.filter((block) =>
      [path, ...results.map((r) => r.path)].some((p) => block.startsWith("=== " + p + " | ")),
    );
    // Older batches only have text headers. A successful sibling must never
    // turn an error block into a live file link.
    const reports = read
      ? excerpts
      : tool.tool_result
          .split(/\n(?=(?:=== )?\[(?:OK|FAILED)\] )/)
          .filter((block) =>
            ["[OK] ", "[FAILED] ", "=== [FAILED] "].some(
              (prefix) =>
                block.startsWith(prefix + path + " (") || block.startsWith(prefix + path + ": "),
            ),
          );
    const legacySuccess = reports.some((report) =>
      read
        ? /^=== .* \| (Line |Empty file)/.test(report)
        : report.startsWith("[OK] ") || /patched: [1-9]\d* of/.test(report),
    );
    const status = results.length
      ? success
        ? "completed"
        : "failed"
      : reports.length && tool.tool_status !== "running"
        ? legacySuccess
          ? "completed"
          : "failed"
        : tool.tool_status;
    return {
      path,
      resolved: results.find((r) => r.resolved_path)?.resolved_path,
      read,
      ranges: results.flatMap((r) => (r.range ? [r.range] : [])),
      diagnostic: diagnostics.join("\n"),
      item: {
        ...tool,
        tool_status: status,
        tool_args: JSON.stringify(
          read ? { paths: [path] } : { operations: ops.length ? ops : [{ path }] },
        ),
        tool_result: reports.length ? reports.join("\n") : tool.tool_result,
        file_outcomes: results,
        is_expanded: false,
      },
    };
  });
}
