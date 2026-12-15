/**
 * Right Sidebar Review Coordinator & Commit Modal Renderer
 * (`apps/ui/src/ts/right-sidebar/main-content/review/review.ts`).
 *
 * Composes the `explorer`-style split workspace for changed files:
 * - Left (`rev-explorer/`): Hierarchical modified file tree (`Changes`)
 * - Right (`rev-editor/`): Full-file syntax-highlighted inline red/green diff viewer
 * - Optional Commit Modal dialog triggered by the `Commit` button in Second Topbar.
 */

import { messagesState } from "../../../main-content/messages/shared/state.js";
import { appState } from "../../../shared/state.js";
import { commitReviewChangesIpc, fetchReviewBranchesIpc } from "./ipc.js";
import { renderRevEditor } from "./rev-editor/revEditor.js";
import { renderRevExplorer } from "./rev-explorer/revExplorer.js";
import { reviewState } from "./state.js";
import type { ReviewDisplayModel } from "./types.js";

function createIcon(iconClass: string): HTMLSpanElement {
  const icon = document.createElement("span");
  icon.className = `ui-icon ${iconClass}`;
  icon.setAttribute("aria-hidden", "true");
  return icon;
}

async function dispatchReviewCommit(model: ReviewDisplayModel): Promise<void> {
  try {
    const res = await commitReviewChangesIpc({
      workspaceDir: appState.getActiveWorkspaceDir(),
      branch: model.commitBranch,
      message: model.commitMessage,
      includeUnstaged: model.commitIncludeUnstaged,
      fileCount: model.allScopeFilesCount,
    });
    reviewState.finishCommit({
      statusMessage: res.summary,
      succeeded: res.ok,
    });
  } catch (err) {
    reviewState.finishCommit({
      statusMessage: err instanceof Error ? err.message : String(err),
      succeeded: false,
    });
  }
}

function buildCommitModal(model: ReviewDisplayModel): HTMLElement {
  const backdrop = document.createElement("div");
  backdrop.className = "review-commit-backdrop";
  backdrop.addEventListener("click", () => {
    reviewState.closeCommitModal();
  });

  const modal = document.createElement("div");
  modal.className = "review-commit-modal";
  modal.setAttribute("role", "dialog");
  modal.setAttribute("aria-modal", "true");
  modal.setAttribute("aria-label", "Commit changes");
  modal.addEventListener("click", (event) => {
    event.stopPropagation();
  });

  const header = document.createElement("div");
  header.className = "review-commit-header";

  const title = document.createElement("h3");
  title.className = "review-commit-title";
  title.textContent = "Commit";

  const closeBtn = document.createElement("button");
  closeBtn.type = "button";
  closeBtn.className = "review-commit-close";
  closeBtn.title = "Close Commit dialog";
  closeBtn.setAttribute("aria-label", "Close Commit dialog");
  closeBtn.appendChild(createIcon("icon-right-sidebar-close"));
  closeBtn.addEventListener("click", () => {
    reviewState.closeCommitModal();
  });

  header.append(title, closeBtn);
  modal.appendChild(header);

  const summaryLine = document.createElement("div");
  summaryLine.className = "review-commit-summary";

  const countText = document.createElement("span");
  countText.textContent = `Commit ${model.allScopeFilesCount} file change${
    model.allScopeFilesCount === 1 ? "" : "s"
  } to `;

  const branchBadge = document.createElement("span");
  branchBadge.className = "review-commit-branch";
  branchBadge.appendChild(createIcon("icon-right-sidebar-git-branch"));
  const branchText = document.createElement("span");
  branchText.textContent = model.commitBranch;
  branchBadge.appendChild(branchText);

  const addSpan = document.createElement("span");
  addSpan.className = "rev-stat-add";
  addSpan.textContent = `+${model.totalInsertions}`;

  const delSpan = document.createElement("span");
  delSpan.className = "rev-stat-del";
  delSpan.textContent = `-${model.totalDeletions}`;

  summaryLine.append(countText, branchBadge, addSpan, delSpan);
  modal.appendChild(summaryLine);

  const checkboxLabel = document.createElement("label");
  checkboxLabel.className = "review-commit-checkbox-row";

  const checkbox = document.createElement("input");
  checkbox.type = "checkbox";
  checkbox.className = "review-commit-checkbox";
  checkbox.checked = model.commitIncludeUnstaged;
  checkbox.addEventListener("change", () => {
    reviewState.setCommitIncludeUnstaged(checkbox.checked);
  });

  const checkboxText = document.createElement("span");
  checkboxText.textContent = "Include unstaged changes";

  checkboxLabel.append(checkbox, checkboxText);
  modal.appendChild(checkboxLabel);

  const textarea = document.createElement("textarea");
  textarea.id = "review-commit-message-input";
  textarea.className = "review-commit-textarea";
  textarea.rows = 3;
  textarea.placeholder = "Describe your changes, or leave empty to auto-generate";
  textarea.value = model.commitMessage;
  textarea.addEventListener("input", () => {
    reviewState.setCommitMessage(textarea.value);
  });
  textarea.addEventListener("keydown", (event: KeyboardEvent) => {
    if (event.key === "Enter" && (event.ctrlKey || event.metaKey)) {
      event.preventDefault();
      void dispatchReviewCommit(model);
    }
  });
  modal.appendChild(textarea);

  const footer = document.createElement("div");
  footer.className = "review-commit-footer";

  const cancelBtn = document.createElement("button");
  cancelBtn.type = "button";
  cancelBtn.className = "review-commit-cancel-btn";
  cancelBtn.textContent = "Cancel";
  cancelBtn.addEventListener("click", () => {
    reviewState.closeCommitModal();
  });

  const commitBtn = document.createElement("button");
  commitBtn.id = "btn-review-confirm-commit";
  commitBtn.type = "button";
  commitBtn.className = "review-commit-submit-btn";
  const label = document.createElement("span");
  label.textContent = "Commit";
  const enterIcon = createIcon("icon-right-sidebar-corner-down-left");
  commitBtn.append(label, enterIcon);
  commitBtn.addEventListener("click", () => {
    void dispatchReviewCommit(model);
  });

  footer.append(cancelBtn, commitBtn);
  modal.appendChild(footer);

  backdrop.appendChild(modal);
  return backdrop;
}

/** Renders the Review split workspace (`rev-explorer` + `rev-editor`) inside `container`. */
export function renderReviewView(container: HTMLElement): void {
  const model = reviewState.buildDisplayModel(messagesState.getItems());

  // Resolve real Git branch whenever Commit modal opens while branch is unset.
  if (model.commitModalOpen && model.commitBranch === "No repo") {
    const workspaceDir = appState.getActiveWorkspaceDir();
    if (workspaceDir) {
      void fetchReviewBranchesIpc(workspaceDir)
        .then((res) => {
          if (res.is_git_repo && res.current_branch) {
            reviewState.setCommitBranch(res.current_branch);
          }
        })
        .catch(() => {
          // Leave "No repo" cleanly if workspace.branches fails or is not a Git repository.
        });
    }
  }

  // Preserve filter input focus if user is currently typing inside `#rev-explorer-filter-input`.
  const existingFilter = document.getElementById(
    "rev-explorer-filter-input",
  ) as HTMLInputElement | null;
  const preserveFilterFocus = Boolean(existingFilter && document.activeElement === existingFilter);
  const selStart = preserveFilterFocus ? (existingFilter?.selectionStart ?? null) : null;

  container.replaceChildren();

  const shell = document.createElement("div");
  shell.className = "review-workspace-shell";

  if (model.lastCommitStatus) {
    const banner = document.createElement("div");
    banner.className = "review-status-banner";
    const text = document.createElement("span");
    text.textContent = model.lastCommitStatus;
    const dismiss = document.createElement("button");
    dismiss.type = "button";
    dismiss.className = "review-status-dismiss";
    dismiss.setAttribute("aria-label", "Dismiss commit status");
    dismiss.appendChild(createIcon("icon-right-sidebar-close"));
    dismiss.addEventListener("click", () => {
      reviewState.clearCommitStatus();
    });
    banner.append(text, dismiss);
    shell.appendChild(banner);
  }

  const split = document.createElement("div");
  split.className = "review-split-row";

  renderRevExplorer(split, model);
  renderRevEditor(split, model);
  shell.appendChild(split);

  if (model.commitModalOpen) {
    shell.appendChild(buildCommitModal(model));
  }

  container.appendChild(shell);

  if (preserveFilterFocus) {
    const nextFilter = document.getElementById(
      "rev-explorer-filter-input",
    ) as HTMLInputElement | null;
    if (nextFilter) {
      nextFilter.focus();
      if (selStart !== null) {
        nextFilter.setSelectionRange(selStart, selStart);
      }
    }
  }
}
