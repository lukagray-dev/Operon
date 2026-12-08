/**
 * User Message Bubble & Inline Prompt Edit Controller
 * (`apps/ui/src/ts/main-content/messages/user/user.ts`).
 *
 * Renders submitted user prompts using the shared Node-based Markdown compiler
 * (never inside `#prompt-textarea`), displays `media_ref` attachment badges,
 * and exposes `Copy` + inline `Edit` (which triggers `session.rollback` + resend).
 */

import { formatFileSize } from "../../input/state.js";
import { copyTextToClipboard, renderMarkdownIntoElement } from "../markdown/markdown.js";
import type { UiUserTurn } from "../shared/types.js";

export interface UserMessageCallbacks {
  isReadOnly: boolean;
  onEditSubmit: (messageId: string, updatedText: string) => Promise<void>;
}

/** Creates the DOM row for a submitted user turn (`user-message-row`). */
export function createUserMessageElement(
  turn: UiUserTurn,
  callbacks: UserMessageCallbacks,
): HTMLElement {
  const row = document.createElement("div");
  row.className = "user-message-row";
  row.setAttribute("data-message-id", turn.id);

  const bubble = document.createElement("div");
  bubble.className = "user-message-bubble markdown-body";

  if (turn.attachments.length > 0) {
    const attRow = document.createElement("div");
    attRow.className = "user-attachment-list";
    for (const att of turn.attachments) {
      const chip = document.createElement("span");
      chip.className = "user-attachment-chip";

      const icon = document.createElement("span");
      icon.className = `ui-icon ${att.mime_type.startsWith("image/") ? "icon-input-image" : "icon-user-attachment"}`;
      icon.setAttribute("aria-hidden", "true");
      chip.appendChild(icon);

      const name = document.createElement("span");
      name.className = "user-attachment-name";
      name.textContent = att.filename;
      chip.appendChild(name);

      const size = document.createElement("span");
      size.className = "user-attachment-size";
      size.textContent = formatFileSize(att.size_bytes);
      chip.appendChild(size);

      attRow.appendChild(chip);
    }
    bubble.appendChild(attRow);
  }

  const prose = document.createElement("div");
  prose.className = "user-message-markdown";
  if (turn.text.trim().length > 0) {
    renderMarkdownIntoElement(prose, turn.text, {
      renderMath: true,
      enhanceCodeBlocks: true,
      highlightSyntax: true,
      showLineNumbers: true,
    });
  }
  bubble.appendChild(prose);

  const actions = document.createElement("div");
  actions.className = "user-message-actions";

  const copyBtn = document.createElement("button");
  copyBtn.type = "button";
  copyBtn.className = "user-action-btn";
  copyBtn.setAttribute("aria-label", "Copy message");
  copyBtn.setAttribute("data-tooltip", "Copy message");

  const copyIcon = document.createElement("span");
  copyIcon.className = "ui-icon icon-msg-copy";
  copyIcon.setAttribute("aria-hidden", "true");
  copyBtn.appendChild(copyIcon);

  copyBtn.addEventListener("click", () => {
    void copyTextToClipboard(turn.text).then((ok) => {
      if (!ok) return;
      copyIcon.className = "ui-icon icon-msg-check";
      window.setTimeout(() => {
        copyIcon.className = "ui-icon icon-msg-copy";
      }, 1500);
    });
  });
  actions.appendChild(copyBtn);

  if (!callbacks.isReadOnly) {
    const editBtn = document.createElement("button");
    editBtn.type = "button";
    editBtn.className = "user-action-btn";
    editBtn.setAttribute("aria-label", "Edit & resend prompt");
    editBtn.setAttribute("data-tooltip", "Edit prompt");

    const editIcon = document.createElement("span");
    editIcon.className = "ui-icon icon-msg-edit";
    editIcon.setAttribute("aria-hidden", "true");
    editBtn.appendChild(editIcon);

    editBtn.addEventListener("click", () => {
      openInlineUserEditor(row, bubble, actions, turn, callbacks.onEditSubmit);
    });
    actions.appendChild(editBtn);
  }

  row.appendChild(bubble);
  row.appendChild(actions);
  return row;
}

function openInlineUserEditor(
  row: HTMLElement,
  bubble: HTMLElement,
  actions: HTMLElement,
  turn: UiUserTurn,
  onEditSubmit: (messageId: string, updatedText: string) => Promise<void>,
): void {
  if (row.querySelector(".user-edit-container")) {
    return;
  }

  // Close any other active inline edit box before opening this one.
  document.querySelectorAll<HTMLElement>(".user-edit-container").forEach((el) => {
    const parentRow = el.closest(".user-message-row");
    if (parentRow) {
      const origBubble = parentRow.querySelector<HTMLElement>(".user-message-bubble");
      const origActions = parentRow.querySelector<HTMLElement>(".user-message-actions");
      if (origBubble) origBubble.hidden = false;
      if (origActions) origActions.hidden = false;
      el.remove();
    }
  });

  bubble.hidden = true;
  actions.hidden = true;

  const editContainer = document.createElement("div");
  editContainer.className = "user-edit-container";

  const textarea = document.createElement("textarea");
  textarea.className = "user-edit-textarea";
  textarea.value = turn.text;
  textarea.rows = 1;
  textarea.placeholder = "Edit prompt...";

  const autoResize = (): void => {
    textarea.style.height = "auto";
    textarea.style.height = `${Math.min(300, Math.max(38, textarea.scrollHeight))}px`;
  };
  textarea.addEventListener("input", autoResize);

  const editActions = document.createElement("div");
  editActions.className = "user-edit-actions";

  const cancelBtn = document.createElement("button");
  cancelBtn.type = "button";
  cancelBtn.className = "user-edit-btn btn-user-edit-cancel";
  cancelBtn.textContent = "Cancel";

  const saveBtn = document.createElement("button");
  saveBtn.type = "button";
  saveBtn.className = "user-edit-btn btn-user-edit-save";
  saveBtn.textContent = "Save & Resend";

  const cancelEdit = (): void => {
    editContainer.remove();
    bubble.hidden = false;
    actions.hidden = false;
  };

  const submitEdit = (): void => {
    const updated = textarea.value.trim();
    if (!updated) {
      return;
    }
    saveBtn.disabled = true;
    cancelBtn.disabled = true;
    void onEditSubmit(turn.id, updated).catch(() => {
      saveBtn.disabled = false;
      cancelBtn.disabled = false;
    });
  };

  cancelBtn.addEventListener("click", cancelEdit);
  saveBtn.addEventListener("click", submitEdit);

  textarea.addEventListener("keydown", (event: KeyboardEvent) => {
    if (event.key === "Escape") {
      event.preventDefault();
      cancelEdit();
    } else if (event.key === "Enter" && (event.ctrlKey || event.metaKey)) {
      event.preventDefault();
      submitEdit();
    }
  });

  editActions.appendChild(cancelBtn);
  editActions.appendChild(saveBtn);
  editContainer.appendChild(textarea);
  editContainer.appendChild(editActions);
  row.insertBefore(editContainer, actions);

  requestAnimationFrame(() => {
    autoResize();
    textarea.focus();
    textarea.setSelectionRange(textarea.value.length, textarea.value.length);
  });
}
