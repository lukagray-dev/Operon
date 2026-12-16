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
import { commitReviewChangesIpc } from "./ipc.js";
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

function commitFileCount(model: ReviewDisplayModel): number {
  return model.commitIncludeUnstaged ? model.allScopeFilesCount : model.stagedFilesCount;
}

async function dispatchReviewCommit(): Promise<void> {
  const model = reviewState.buildDisplayModel(messagesState.getItems());
  const sessionId = appState.getActiveSessionId();
  if (
    !sessionId ||
    model.scope !== "uncommitted" ||
    !model.commitMessage.trim() ||
    !commitFileCount(model) ||
    model.liveCommitBranch !== model.commitBranch
  )
    return;
  const token = reviewState.beginCommit();
  if (!token) return;
  try {
    const res = await commitReviewChangesIpc({
      sessionId,
      branch: model.commitBranch,
      message: model.commitMessage,
      includeUnstaged: model.commitIncludeUnstaged,
    });
    reviewState.finishCommit(
      {
        statusMessage: res.summary,
        succeeded: res.ok,
      },
      token,
    );
  } catch (err) {
    reviewState.finishCommit(
      {
        statusMessage: err instanceof Error ? err.message : String(err),
        succeeded: false,
      },
      token,
    );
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
  closeBtn.disabled = model.commitPending;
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
  const count = commitFileCount(model);
  countText.textContent = `Commit ${count} file change${count === 1 ? "" : "s"} to `;

  const branchBadge = document.createElement("span");
  branchBadge.className = "review-commit-branch";
  branchBadge.appendChild(createIcon("icon-right-sidebar-git-branch"));
  const branchText = document.createElement("span");
  branchText.textContent = model.commitBranch;
  branchBadge.appendChild(branchText);

  summaryLine.append(countText, branchBadge);
  modal.appendChild(summaryLine);

  const checkboxLabel = document.createElement("label");
  checkboxLabel.className = "review-commit-checkbox-row";

  const checkbox = document.createElement("input");
  checkbox.type = "checkbox";
  checkbox.className = "review-commit-checkbox";
  checkbox.checked = model.commitIncludeUnstaged;
  checkbox.disabled = model.commitPending;
  checkbox.addEventListener("change", () => {
    reviewState.setCommitIncludeUnstaged(checkbox.checked);
  });

  const checkboxText = document.createElement("span");
  checkboxText.textContent = "Stage all changes, including untracked files";

  checkboxLabel.append(checkbox, checkboxText);
  modal.appendChild(checkboxLabel);

  const textarea = document.createElement("textarea");
  textarea.id = "review-commit-message-input";
  textarea.className = "review-commit-textarea";
  textarea.rows = 3;
  textarea.placeholder = "Commit message";
  textarea.setAttribute("aria-label", "Commit message");
  textarea.readOnly = model.commitPending;
  textarea.value = model.commitMessage;
  textarea.addEventListener("input", () => {
    reviewState.setCommitMessage(textarea.value);
    updateSubmit();
  });
  textarea.addEventListener("keydown", (event: KeyboardEvent) => {
    if (event.key === "Enter" && (event.ctrlKey || event.metaKey)) {
      event.preventDefault();
      if (!commitBtn.disabled) void dispatchReviewCommit();
    }
  });
  modal.appendChild(textarea);

  if (model.lastCommitStatus) {
    const status = document.createElement("div");
    status.className = "review-status-banner";
    status.setAttribute("role", "alert");
    status.textContent = model.lastCommitStatus;
    modal.append(status);
  }

  const footer = document.createElement("div");
  footer.className = "review-commit-footer";

  const cancelBtn = document.createElement("button");
  cancelBtn.type = "button";
  cancelBtn.className = "review-commit-cancel-btn";
  cancelBtn.textContent = "Cancel";
  cancelBtn.disabled = model.commitPending;
  cancelBtn.addEventListener("click", () => {
    reviewState.closeCommitModal();
  });

  const commitBtn = document.createElement("button");
  commitBtn.id = "btn-review-confirm-commit";
  commitBtn.type = "button";
  commitBtn.className = "review-commit-submit-btn";
  const label = document.createElement("span");
  label.textContent = model.commitPending ? "Committing…" : "Commit";
  const enterIcon = createIcon("icon-right-sidebar-corner-down-left");
  commitBtn.append(label, enterIcon);
  commitBtn.addEventListener("click", () => {
    void dispatchReviewCommit();
  });
  function updateSubmit() {
    commitBtn.disabled =
      model.commitPending ||
      !count ||
      !textarea.value.trim() ||
      model.liveCommitBranch !== model.commitBranch;
  }
  updateSubmit();

  footer.append(cancelBtn, commitBtn);
  modal.appendChild(footer);

  backdrop.appendChild(modal);
  return backdrop;
}

/** Renders the Review split workspace (`rev-explorer` + `rev-editor`) inside `container`. */
export function renderReviewView(container: HTMLElement): void {
  const model = reviewState.buildDisplayModel(messagesState.getItems());

  // Live diff and status responses can redraw Review while the dialog is open.
  const previousInput = container.querySelector<HTMLTextAreaElement>(
    "#review-commit-message-input",
  );
  const restoreInput = previousInput && previousInput === document.activeElement;

  // Preserve filter input focus if user is currently typing inside `#rev-explorer-filter-input`.
  const existingFilter = document.getElementById(
    "rev-explorer-filter-input",
  ) as HTMLInputElement | null;
  const preserveFilterFocus = Boolean(existingFilter && document.activeElement === existingFilter);
  const selStart = preserveFilterFocus ? (existingFilter?.selectionStart ?? null) : null;

  container.replaceChildren();

  const shell = document.createElement("div");
  shell.className = "review-workspace-shell";

  if (model.lastCommitStatus && !model.commitModalOpen) {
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
  if (model.commitModalOpen && (!previousInput || restoreInput)) {
    const input = container.querySelector<HTMLTextAreaElement>("#review-commit-message-input");
    input?.focus();
    if (restoreInput)
      input?.setSelectionRange(previousInput.selectionStart, previousInput.selectionEnd);
  }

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
