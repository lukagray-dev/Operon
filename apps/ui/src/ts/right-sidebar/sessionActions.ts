/** Keep the order, labels, and host capabilities identical in both session surfaces. */
import type { AppStateSnapshot, RightSidebarTabId } from "../shared/state.js";

const workActions: ReadonlyArray<{ id: RightSidebarTabId; label: string; iconClass: string }> = [
  { id: "files", label: "Open File", iconClass: "icon-right-sidebar-open-file" },
  { id: "review", label: "Review", iconClass: "icon-right-sidebar-review" },
  { id: "terminal", label: "Terminal", iconClass: "icon-right-sidebar-terminal" },
  { id: "browser", label: "Browser", iconClass: "icon-right-sidebar-browser" },
  { id: "side-chat", label: "Side Question", iconClass: "icon-right-sidebar-side-question" },
];

export function getSessionActions(snapshot: AppStateSnapshot) {
  const effectiveHost =
    snapshot.hostKind === "mobile" && snapshot.remoteStatus.connected
      ? (snapshot.remoteStatus.device?.host ?? "desktop")
      : snapshot.hostKind;
  return workActions.flatMap((action) => {
    if (action.id === "side-chat") {
      return [{ ...action, label: snapshot.activeMode === "research" ? "Side Chat" : action.label }];
    }
    if (action.id === "browser") return ["desktop", "vscode"].includes(effectiveHost) ? [action] : [];
    if (snapshot.activeMode === "research" || effectiveHost === "vscode") return [];
    if (action.id === "terminal" && effectiveHost !== "desktop") return [];
    return [action];
  });
}
