/**
 * Explorer Tab Split Coordinator
 * (`apps/ui/src/ts/right-sidebar/main-content/explorer/explorer.ts`).
 *
 * Composes `exp-sidebar` (left workspace tree) and `exp-editor` (right code editor)
 * inside `#right-sidebar-main` when an `"explorer"` tab is active.
 */

import { appState } from "../../../shared/state.js";
import type { RightSidebarDisplayModel } from "../../types.js";
import { renderExplorerEditor } from "./exp-editor/expEditor.js";
import {
  refreshExplorerWorkspace,
  renderExplorerSidebar,
  setExplorerCacheUpdateListener,
} from "./exp-sidebar/expSidebar.js";

export { refreshExplorerWorkspace, setExplorerCacheUpdateListener };

/** Renders the Explorer Left Sidebar + Right Editor split workspace inside `container`. */
export function renderExplorerWorkspace(
  container: HTMLElement,
  model: RightSidebarDisplayModel,
): void {
  const workspaceDir = appState.getActiveWorkspaceDir();
  // Keep the editor connected while refreshing the tree, so a streaming
  // conversation or directory response cannot interrupt typing or undo.
  let split = container.querySelector<HTMLElement>(":scope > .explorer-workspace");
  if (!split) {
    split = document.createElement("div");
    split.className = "explorer-workspace";
    container.replaceChildren(split);
  }
  const previousTree = split.querySelector(".explorer-pane");
  if (model.explorerSidebarOpen) {
    const tree = document.createDocumentFragment();
    renderExplorerSidebar(tree, workspaceDir, model.activeTab?.filePath);
    if (previousTree) previousTree.replaceWith(tree);
    else split.prepend(tree);
  } else {
    previousTree?.remove();
  }

  renderExplorerEditor(split, model.activeTab?.filePath);
}
