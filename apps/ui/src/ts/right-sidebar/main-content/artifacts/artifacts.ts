/**
 * Right Sidebar Artifacts Viewer Renderer
 * (`apps/ui/src/ts/right-sidebar/main-content/artifacts/artifacts.ts`).
 *
 * Renders Markdown artifacts (`Walkthrough`, `Implementation Plan`, `.operon/*.md`)
 * using Operon's shared Markdown & code-card renderer (`liveMarkdownRenderer`),
 * with a clean scrollable typography layout matching Screenshot 3.
 */

import { renderMarkdownIntoElement } from "../../../main-content/messages/markdown/markdown.js";
import { messagesState } from "../../../main-content/messages/shared/state.js";
import { rightSidebarState } from "../../state.js";
import type { RightSidebarTab } from "../../types.js";
import { resolveArtifactDocument } from "./state.js";

function createIcon(iconClass: string): HTMLSpanElement {
  const icon = document.createElement("span");
  icon.className = `ui-icon ${iconClass}`;
  icon.setAttribute("aria-hidden", "true");
  return icon;
}

/** Renders the active Artifact Markdown document inside `#right-sidebar-main`. */
export function renderArtifactsView(container: HTMLElement, tab: RightSidebarTab): void {
  const docModel = resolveArtifactDocument(messagesState.getItems(), {
    title: tab.title,
    filePath: tab.filePath,
  });

  container.replaceChildren();

  const shell = document.createElement("section");
  shell.className = "artifacts-shell";
  shell.setAttribute("aria-label", docModel.title);

  if (!docModel.hasContent || docModel.markdownContent === null) {
    const empty = document.createElement("div");
    empty.className = "artifacts-empty-state";
    empty.appendChild(
      createIcon(
        docModel.kind === "walkthrough"
          ? "icon-right-sidebar-walkthrough"
          : "icon-right-sidebar-plan",
      ),
    );

    const title = document.createElement("div");
    title.className = "artifacts-empty-title";
    title.textContent = docModel.title;

    const sub = document.createElement("div");
    sub.className = "artifacts-empty-subtitle";
    sub.textContent = docModel.filePath
      ? `No inline content cached yet for ${docModel.filePath}. Disk artifact streaming will attach during backend wiring.`
      : "No artifact document content is available yet for this session.";

    empty.append(title, sub);

    if (docModel.filePath) {
      const openInExplorerBtn = document.createElement("button");
      openInExplorerBtn.type = "button";
      openInExplorerBtn.className = "artifacts-empty-action";
      openInExplorerBtn.textContent = "Inspect in Explorer";
      openInExplorerBtn.addEventListener("click", () => {
        rightSidebarState.openTab({
          kind: "explorer",
          title: docModel.title,
          filePath: docModel.filePath,
        });
      });
      empty.appendChild(openInExplorerBtn);
    }

    shell.appendChild(empty);
    container.appendChild(shell);
    return;
  }

  const scrollArea = document.createElement("div");
  scrollArea.className = "artifacts-scroll";

  const markdownWrap = document.createElement("article");
  markdownWrap.className = "markdown-body artifacts-document";
  renderMarkdownIntoElement(markdownWrap, docModel.markdownContent, { renderMath: true });

  scrollArea.appendChild(markdownWrap);
  shell.appendChild(scrollArea);
  container.appendChild(shell);
}
