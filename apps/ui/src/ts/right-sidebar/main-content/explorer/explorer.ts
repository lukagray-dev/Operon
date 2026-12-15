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
  container.replaceChildren();

  const split = document.createElement("div");
  split.className = "explorer-workspace";

  if (model.explorerSidebarOpen) {
    renderExplorerSidebar(split, workspaceDir, model.activeTab?.filePath);
  }

  renderExplorerEditor(split, model.activeTab?.filePath);
  container.appendChild(split);
}
