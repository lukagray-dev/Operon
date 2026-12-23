/** Register a marketplace source through the existing Connector Settings store. */

import type { McpMarketplaceSource } from "../../../shared/types.js";
import { openHostLink } from "../../../shared/links.js";

const GUIDE = "https://developers.openai.com/plugins/build/plugins#marketplace-metadata";

/** Detect HTTPS MCP Registry endpoints (`meta.json` static indexes or `/v0.1/servers` APIs). */
export function isRegistrySourceUrl(raw: string): boolean {
  try {
    const url = new URL(raw.trim());
    if (url.protocol !== "https:" || url.username || url.password || url.hash) return false;
    const path = url.pathname.replace(/\/+$/, "");
    return path.endsWith("/meta.json") || path.endsWith("/v0.1/servers");
  } catch {
    return false;
  }
}

/** The checkout options are kept separate from the source for later catalog loading. */
export function parseMarketplaceSource(
  source: string,
  gitRef: string,
  paths: string,
): McpMarketplaceSource {
  const trimmed = source.trim();
  if (!trimmed) throw new Error("Enter a marketplace source.");
  if (isRegistrySourceUrl(trimmed)) {
    return {
      source: trimmed,
      kind: "registry",
    };
  }
  const ref = gitRef.trim();
  const sparsePaths = [
    ...new Set(
      paths
        .split(/\r?\n/)
        .map((path) => path.trim())
        .filter(Boolean),
    ),
  ];
  if (
    sparsePaths.some(
      (path) => /^(?:[\\/]|[A-Za-z]:)/.test(path) || path.split(/[\\/]/).includes(".."),
    )
  ) {
    throw new Error("Sparse paths must be relative to the repository.");
  }
  return {
    source: trimmed,
    ...(ref ? { ref } : {}),
    ...(sparsePaths.length ? { sparse_paths: sparsePaths } : {}),
  };
}

/** Open a native modal so keyboard focus stays inside the form while it is open. */
export function showMarketplaceDialog(save: (source: McpMarketplaceSource) => Promise<void>): void {
  const dialog = document.createElement("dialog");
  dialog.className = "dialog-card marketplace-dialog";
  dialog.setAttribute("aria-labelledby", "marketplace-title");

  const form = document.createElement("form");
  const body = document.createElement("div");
  body.className = "dialog-body";
  const header = document.createElement("header");
  header.className = "marketplace-header";
  const title = document.createElement("h3");
  title.id = "marketplace-title";
  title.className = "dialog-title";
  title.textContent = "Add plugin marketplace";
  const close = document.createElement("button");
  close.type = "button";
  close.className = "marketplace-close";
  close.setAttribute("aria-label", "Close");
  const closeIcon = document.createElement("span");
  closeIcon.className = "ui-icon icon-settings-close";
  closeIcon.setAttribute("aria-hidden", "true");
  close.append(closeIcon);
  close.onclick = () => dialog.close();
  header.append(title, close);
  const description = document.createElement("p");
  description.className = "dialog-message";
  description.textContent =
    "Save a GitHub repository, Git URL, MCP Registry URL, or local folder as a marketplace source. ";
  const learn = document.createElement("a");
  learn.href = GUIDE;
  learn.textContent = "Learn more";
  learn.onclick = (event) => {
    event.preventDefault();
    void openHostLink(GUIDE).catch(() => {
      status.textContent = "Could not open the guide.";
    });
  };
  description.append(learn);
  body.append(header, description);

  const source = document.createElement("input");
  source.required = true;
  source.autofocus = true;
  const ref = document.createElement("input");
  const paths = document.createElement("textarea");
  paths.rows = 3;
  for (const [label, field, placeholder] of [
    ["Source", source, "owner/repo, Registry URL, Git URL, or local folder"],
    ["Git ref (optional)", ref, "main"],
    ["Sparse paths (optional)", paths, "One repository path per line"],
  ] as const) {
    const wrapper = document.createElement("label");
    wrapper.className = "marketplace-field";
    field.className = "dialog-input";
    field.placeholder = placeholder;
    wrapper.append(label, field);
    body.append(wrapper);
  }

  const status = document.createElement("p");
  status.className = "dialog-message";
  status.setAttribute("role", "status");
  body.append(status);
  const footer = document.createElement("div");
  footer.className = "dialog-footer";
  const cancel = document.createElement("button");
  cancel.type = "button";
  cancel.className = "dialog-btn dialog-btn-cancel";
  cancel.textContent = "Cancel";
  cancel.onclick = () => dialog.close();
  const submit = document.createElement("button");
  submit.type = "submit";
  submit.className = "dialog-btn dialog-btn-confirm";
  submit.textContent = "Add marketplace";
  submit.disabled = true;
  source.oninput = () => {
    submit.disabled = !source.value.trim();
  };
  footer.append(cancel, submit);

  form.addEventListener("submit", async (event) => {
    event.preventDefault();
    const controls = [source, ref, paths, cancel, close, submit];
    controls.forEach((control) => {
      control.disabled = true;
    });
    status.textContent = "";
    try {
      await save(parseMarketplaceSource(source.value, ref.value, paths.value));
      dialog.close();
    } catch (error) {
      status.textContent = error instanceof Error ? error.message : String(error);
      controls.forEach((control) => {
        control.disabled = false;
      });
      submit.disabled = !source.value.trim();
    }
  });
  dialog.addEventListener("cancel", (event) => {
    if (cancel.disabled) event.preventDefault();
  });
  dialog.addEventListener("keydown", (event) => {
    if (event.key === "Escape") event.stopPropagation();
  });
  dialog.addEventListener("close", () => dialog.remove(), { once: true });
  form.append(body, footer);
  dialog.append(form);
  document.body.append(dialog);
  dialog.showModal();
}
