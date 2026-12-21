/** Both artifact menus use the same host-aware link to the source file. */
import { showConfirmDialog } from "../../../shared/dialog.js";
import { getRpc } from "../../../shared/rpc.js";
import { appState } from "../../../shared/state.js";
import { rightSidebarState } from "../../state.js";

export async function openArtifactSource(path: string, title: string): Promise<void> {
  if (appState.getEffectiveHostKind() !== "vscode") {
    rightSidebarState.openTab({ kind: "explorer", title, filePath: path });
    return;
  }
  try {
    await getRpc().call("shell.open_file", {
      session_id: appState.getActiveSessionId(),
      path,
      ranges: [],
    });
  } catch (error) {
    await showConfirmDialog({
      title: "Unable to open artifact",
      message: String(error),
      hideCancel: true,
      confirmText: "Close",
    });
  }
}
