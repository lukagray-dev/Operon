/**
 * Shared Liquid Glass modal dialog helpers (`Confirm`, `Prompt`, `Choice Selection`).
 *
 * Replaces native browser `window.confirm` / `window.prompt` calls with
 * strict-CSP, XSS-safe DOM modals (`textContent` only—zero `innerHTML`
 * string interpolation of user titles or workspace names).
 */

export type DialogIconKind = "info" | "warning" | "trash" | "pencil" | "folder" | "share";

export interface ConfirmDialogOptions {
  title: string;
  message: string;
  confirmText?: string;
  cancelText?: string;
  hideCancel?: boolean;
  isDanger?: boolean;
  icon?: DialogIconKind;
}

export interface PromptDialogOptions {
  title: string;
  message?: string;
  defaultValue?: string;
  placeholder?: string;
  confirmText?: string;
  cancelText?: string;
  icon?: DialogIconKind;
}

export interface SelectDialogOption {
  value: string;
  label: string;
  description?: string;
  iconClass?: string;
}

export interface SelectDialogOptions {
  title: string;
  message?: string;
  options: SelectDialogOption[];
  initialValue?: string;
  confirmText?: string;
  cancelText?: string;
  icon?: DialogIconKind;
}

const ICON_CLASS_BY_KIND: Record<DialogIconKind, string> = {
  info: "icon-dialog-info",
  warning: "icon-dialog-warning",
  trash: "icon-dialog-trash",
  pencil: "icon-dialog-pencil",
  folder: "icon-dialog-folder",
  share: "icon-dialog-share",
};

/** Builds the shared Liquid Glass modal shell (`overlay`, `card`, `body`, `footer`). */
function buildDialogShell(
  title: string,
  message: string | undefined,
  iconKind: DialogIconKind,
  isDanger: boolean,
): {
  overlay: HTMLDivElement;
  body: HTMLDivElement;
  footer: HTMLDivElement;
} {
  const overlay = document.createElement("div");
  overlay.className = "dialog-overlay";
  overlay.setAttribute("role", "dialog");
  overlay.setAttribute("aria-modal", "true");

  const card = document.createElement("div");
  card.className = "dialog-card";

  const body = document.createElement("div");
  body.className = "dialog-body";

  const header = document.createElement("div");
  header.className = "dialog-header";

  const badge = document.createElement("div");
  badge.className = `dialog-icon-badge ${isDanger ? "danger" : ""}`;
  const icon = document.createElement("span");
  icon.className = `dialog-icon ${ICON_CLASS_BY_KIND[iconKind]}`;
  icon.setAttribute("aria-hidden", "true");
  badge.appendChild(icon);

  const textWrap = document.createElement("div");
  textWrap.className = "dialog-text-content";

  const titleEl = document.createElement("h3");
  titleEl.className = "dialog-title";
  titleEl.textContent = title;
  textWrap.appendChild(titleEl);

  if (message) {
    const msgEl = document.createElement("p");
    msgEl.className = "dialog-message";
    msgEl.textContent = message;
    textWrap.appendChild(msgEl);
  }

  header.appendChild(badge);
  header.appendChild(textWrap);
  body.appendChild(header);

  const footer = document.createElement("div");
  footer.className = "dialog-footer";

  card.appendChild(body);
  card.appendChild(footer);
  overlay.appendChild(card);

  return { overlay, body, footer };
}

/** Shows a monochrome/danger confirmation dialog and resolves to `true` or `false`. */
export function showConfirmDialog(options: ConfirmDialogOptions): Promise<boolean> {
  const isDanger = Boolean(options.isDanger);
  const { overlay, footer } = buildDialogShell(
    options.title,
    options.message,
    options.icon ?? (isDanger ? "trash" : "warning"),
    isDanger,
  );

  let cancelBtn: HTMLButtonElement | null = null;
  if (!options.hideCancel) {
    cancelBtn = document.createElement("button");
    cancelBtn.type = "button";
    cancelBtn.className = "dialog-btn dialog-btn-cancel";
    cancelBtn.textContent = options.cancelText ?? "Cancel";
    footer.appendChild(cancelBtn);
  }

  const confirmBtn = document.createElement("button");
  confirmBtn.type = "button";
  confirmBtn.className = `dialog-btn dialog-btn-confirm ${isDanger ? "danger" : ""}`;
  confirmBtn.textContent = options.confirmText ?? (isDanger ? "Delete" : "Confirm");

  footer.appendChild(confirmBtn);
  document.body.appendChild(overlay);
  confirmBtn.focus();

  return new Promise((resolve) => {
    const cleanup = (result: boolean) => {
      window.removeEventListener("keydown", onKeydown);
      overlay.remove();
      resolve(result);
    };

    const onKeydown = (event: KeyboardEvent) => {
      if (event.key === "Escape") {
        event.preventDefault();
        cleanup(false);
      } else if (event.key === "Enter") {
        event.preventDefault();
        cleanup(true);
      }
    };

    window.addEventListener("keydown", onKeydown);
    cancelBtn?.addEventListener("click", () => cleanup(false));
    confirmBtn.addEventListener("click", () => cleanup(true));
    overlay.addEventListener("click", (event) => {
      if (event.target === overlay) {
        cleanup(false);
      }
    });
  });
}

/** Shows a text prompt dialog and resolves with the submitted string or `null` if cancelled. */
export function showPromptDialog(options: PromptDialogOptions): Promise<string | null> {
  const { overlay, body, footer } = buildDialogShell(
    options.title,
    options.message,
    options.icon ?? "pencil",
    false,
  );

  const input = document.createElement("input");
  input.type = "text";
  input.className = "dialog-input";
  input.value = options.defaultValue ?? "";
  input.placeholder = options.placeholder ?? "";
  input.spellcheck = false;
  input.autocomplete = "off";
  body.appendChild(input);

  const cancelBtn = document.createElement("button");
  cancelBtn.type = "button";
  cancelBtn.className = "dialog-btn dialog-btn-cancel";
  cancelBtn.textContent = options.cancelText ?? "Cancel";

  const confirmBtn = document.createElement("button");
  confirmBtn.type = "button";
  confirmBtn.className = "dialog-btn dialog-btn-confirm";
  confirmBtn.textContent = options.confirmText ?? "Save";

  footer.appendChild(cancelBtn);
  footer.appendChild(confirmBtn);
  document.body.appendChild(overlay);
  input.focus();
  input.select();

  return new Promise((resolve) => {
    const cleanup = (value: string | null) => {
      window.removeEventListener("keydown", onKeydown);
      overlay.remove();
      resolve(value);
    };

    const onKeydown = (event: KeyboardEvent) => {
      if (event.key === "Escape") {
        event.preventDefault();
        cleanup(null);
      } else if (event.key === "Enter") {
        event.preventDefault();
        cleanup(input.value);
      }
    };

    window.addEventListener("keydown", onKeydown);
    cancelBtn.addEventListener("click", () => cleanup(null));
    confirmBtn.addEventListener("click", () => cleanup(input.value));
    overlay.addEventListener("click", (event) => {
      if (event.target === overlay) {
        cleanup(null);
      }
    });
  });
}

/** Shows a clickable choice-list modal (used by `Move to...`) and resolves the picked `value`. */
export function showSelectDialog(options: SelectDialogOptions): Promise<string | null> {
  const { overlay, body, footer } = buildDialogShell(
    options.title,
    options.message,
    options.icon ?? "folder",
    false,
  );

  let selectedValue = options.initialValue ?? options.options[0]?.value ?? "";
  const list = document.createElement("div");
  list.className = "dialog-choice-list";

  const choiceButtons: HTMLButtonElement[] = [];
  for (const item of options.options) {
    const btn = document.createElement("button");
    btn.type = "button";
    btn.className = `dialog-choice-btn ${item.value === selectedValue ? "is-selected" : ""}`;
    btn.dataset.value = item.value;

    const labelSpan = document.createElement("span");
    labelSpan.textContent = item.label;
    btn.appendChild(labelSpan);

    if (item.description) {
      const descSpan = document.createElement("span");
      descSpan.textContent = item.description;
      btn.appendChild(descSpan);
    }

    btn.addEventListener("click", () => {
      selectedValue = item.value;
      for (const other of choiceButtons) {
        other.classList.toggle("is-selected", other.dataset.value === selectedValue);
      }
    });

    choiceButtons.push(btn);
    list.appendChild(btn);
  }
  body.appendChild(list);

  const cancelBtn = document.createElement("button");
  cancelBtn.type = "button";
  cancelBtn.className = "dialog-btn dialog-btn-cancel";
  cancelBtn.textContent = options.cancelText ?? "Cancel";

  const confirmBtn = document.createElement("button");
  confirmBtn.type = "button";
  confirmBtn.className = "dialog-btn dialog-btn-confirm";
  confirmBtn.textContent = options.confirmText ?? "Move";

  footer.appendChild(cancelBtn);
  footer.appendChild(confirmBtn);
  document.body.appendChild(overlay);
  confirmBtn.focus();

  return new Promise((resolve) => {
    const cleanup = (value: string | null) => {
      window.removeEventListener("keydown", onKeydown);
      overlay.remove();
      resolve(value);
    };

    const onKeydown = (event: KeyboardEvent) => {
      if (event.key === "Escape") {
        event.preventDefault();
        cleanup(null);
      } else if (event.key === "Enter") {
        event.preventDefault();
        cleanup(selectedValue);
      }
    };

    window.addEventListener("keydown", onKeydown);
    cancelBtn.addEventListener("click", () => cleanup(null));
    confirmBtn.addEventListener("click", () => cleanup(selectedValue));
    overlay.addEventListener("click", (event) => {
      if (event.target === overlay) {
        cleanup(null);
      }
    });
  });
}

/**
 * Displays a Liquid Glass action-list dialog (e.g. for Desktop sharing options)
 * where clicking an option immediately resolves with its `value`.
 */
export function showActionDialog(options: {
  title: string;
  message?: string;
  options: SelectDialogOption[];
  cancelText?: string;
  icon?: DialogIconKind;
}): Promise<string | null> {
  const { overlay, body, footer } = buildDialogShell(
    options.title,
    options.message,
    options.icon ?? "info",
    false,
  );

  const list = document.createElement("div");
  list.className = "dialog-choice-list";

  const cancelBtn = document.createElement("button");
  cancelBtn.type = "button";
  cancelBtn.className = "dialog-btn dialog-btn-cancel";
  cancelBtn.textContent = options.cancelText ?? "Close";
  footer.appendChild(cancelBtn);

  return new Promise((resolve) => {
    const cleanup = (value: string | null) => {
      window.removeEventListener("keydown", onKeydown);
      overlay.remove();
      resolve(value);
    };

    const onKeydown = (event: KeyboardEvent) => {
      if (event.key === "Escape") {
        event.preventDefault();
        cleanup(null);
      }
    };

    for (const item of options.options) {
      const btn = document.createElement("button");
      btn.type = "button";
      btn.className = "dialog-choice-btn";
      btn.dataset.value = item.value;

      if (item.iconClass) {
        btn.classList.add("dialog-choice-with-icon");
        const icon = document.createElement("span");
        icon.className = "ui-icon " + item.iconClass;
        icon.setAttribute("aria-hidden", "true");
        btn.appendChild(icon);
      }
      const labelSpan = document.createElement("span");
      labelSpan.textContent = item.label;
      btn.appendChild(labelSpan);

      if (item.description) {
        const descSpan = document.createElement("span");
        descSpan.textContent = item.description;
        btn.appendChild(descSpan);
      }

      btn.addEventListener("click", () => cleanup(item.value));
      list.appendChild(btn);
    }

    body.appendChild(list);
    document.body.appendChild(overlay);
    const firstBtn = list.querySelector("button");
    (firstBtn ?? cancelBtn).focus();

    window.addEventListener("keydown", onKeydown);
    cancelBtn.addEventListener("click", () => cleanup(null));
    overlay.addEventListener("click", (event) => {
      if (event.target === overlay) {
        cleanup(null);
      }
    });
  });
}
