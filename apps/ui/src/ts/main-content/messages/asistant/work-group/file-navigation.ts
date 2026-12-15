/** Keep host-specific navigation out of the streaming message model. */
import { appState } from "../../../../shared/state.js";
import { rightSidebarState } from "../../../../right-sidebar/state.js";
import { reviewState } from "../../../../right-sidebar/main-content/review/state.js";
import { revealFile } from "../../../../right-sidebar/main-content/explorer/exp-sidebar/expSidebar.js";
import { setReadTarget } from "../../../../right-sidebar/main-content/explorer/exp-editor/expEditor.js";
import { openNative } from "../../../../right-sidebar/main-content/explorer/exp-editor/ipc.js";
import { localPath, type FileActivity } from "./file-activity.js";

/** A pre-metadata read is verifiable only with a complete, matching header and body. */
async function legacyRanges(activity: FileActivity) {
  const { sliceDigest } =
    await import("../../../../right-sidebar/main-content/explorer/exp-editor/state.js");
  const ranges = [];
  for (const block of activity.item.tool_result.split(
    /\n(?==== .*? \| (?:Line |Empty file|ERROR:))/,
  )) {
    if (!block.startsWith("=== " + activity.path + " | ")) continue;
    const header = /^=== .*? \| Line (\d+) to (\d+|End Of File)(?::[^\n]*)? ===\n/.exec(block);
    if (!header) continue;
    const body = block.slice(header[0].length);
    const start = Number(header[1]);
    const end = start + body.split("\n").length - 1;
    if (header[2] !== "End Of File" && Number(header[2]) !== end) continue;
    ranges.push({ start, end, sha256: await sliceDigest(body) });
  }
  return ranges;
}

export async function navigateFile(activity: FileActivity) {
  const session_id = appState.getActiveSessionId();
  if (!session_id) throw new Error("Open a session to view this file.");
  const path = localPath(activity.resolved ?? activity.path, appState.getActiveWorkspaceDir());
  const ranges =
    activity.read && !activity.item.file_outcomes?.length
      ? await legacyRanges(activity)
      : activity.ranges;
  if (session_id !== appState.getActiveSessionId()) return;
  const target = {
    session_id,
    path,
    call_id: activity.item.call_id,
    ranges,
    storedExcerpt: activity.read ? activity.item.tool_result : undefined,
  };
  if (appState.getHostKind() === "vscode") {
    await openNative({ ...target, path: activity.resolved ?? path }, activity.read);
    return;
  }
  if (activity.read) {
    revealFile(path);
    setReadTarget(target);
    rightSidebarState.setExplorerSidebarOpen(true);
    rightSidebarState.openTab({ kind: "explorer", filePath: path });
  } else {
    reviewState.openAgentFile(path, activity.resolved);
    rightSidebarState.openTab({ kind: "review" });
  }
  appState.setRightSidebarOpen(true);
}
