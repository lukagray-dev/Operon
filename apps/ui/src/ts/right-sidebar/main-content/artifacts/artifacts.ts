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
import { appState } from "../../../shared/state.js";
import { openArtifactSource } from "./ipc.js";
import type { RightSidebarTab } from "../../types.js";
import { resolveArtifactDocument } from "./state.js";

function createIcon(iconClass: string): HTMLSpanElement {
  const icon = document.createElement("span");
  icon.className = `ui-icon ${iconClass}`;
  icon.setAttribute("aria-hidden", "true");
  return icon;
}

function parseArtifactSourceHref(rawHref: string): string {
  let clean = rawHref.trim().split("#")[0];
  if (/^file:\/\//i.test(clean)) {
    clean = decodeURIComponent(clean.replace(/^file:\/\//i, ""));
    if (/^\/[a-zA-Z]:/.test(clean)) {
      clean = clean.slice(1);
    }
  }
  return clean;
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
      ? `No cached content found for ${docModel.filePath} in this session.`
      : "No artifact document content is available for this session.";

    empty.append(title, sub);

    if (docModel.filePath) {
      const openInExplorerBtn = document.createElement("button");
      openInExplorerBtn.type = "button";
      openInExplorerBtn.className = "artifacts-empty-action";
      openInExplorerBtn.textContent =
        appState.getEffectiveHostKind() === "vscode" ? "Open in Editor" : "Inspect in Explorer";
      openInExplorerBtn.addEventListener("click", () => {
        void openArtifactSource(docModel.filePath, docModel.title);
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
  renderMarkdownIntoElement(markdownWrap, docModel.markdownContent, {
    renderMath: true,
    onLocalLinkClick: (href) => {
      const targetPath = parseArtifactSourceHref(href);
      if (targetPath) {
        const name = targetPath.split(/[/\\]/).pop() || tab.title;
        void openArtifactSource(targetPath, name);
      }
    },
  });

  scrollArea.appendChild(markdownWrap);
  shell.appendChild(scrollArea);
  container.appendChild(shell);
}
