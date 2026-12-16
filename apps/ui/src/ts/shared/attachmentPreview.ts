/** Shared thumbnail and modal for draft, transcript, and session media. */
export interface AttachmentPreview {
  filename: string;
  mimeType: string;
  load?: () => Promise<string>;
}

export const DRAFT_ATTACHMENT_LIMIT = 4 * 1024 * 1024;

export function isPreviewImage(mime: string): boolean {
  return /^image\/(png|jpeg|gif|webp|avif|bmp)$/i.test(mime);
}

export function canPreviewAttachment(mime: string): boolean {
  return (
    isPreviewImage(mime) ||
    /^(video\/(mp4|webm|ogg)|audio\/(mpeg|mp4|ogg|wav|webm)|text\/plain)$/i.test(mime)
  );
}

export function readDraftAttachment(file: File): Promise<string> {
  if (!file.size || file.size > DRAFT_ATTACHMENT_LIMIT) {
    return Promise.reject(new Error(`${file.name} must contain between 1 byte and 4 MB.`));
  }
  return new Promise((resolve, reject) => {
    const reader = new FileReader();
    reader.onload = () => {
      const data = typeof reader.result === "string" ? reader.result.split(",", 2)[1] : "";
      if (data) resolve(data);
      else reject(new Error(`Unable to read ${file.name}.`));
    };
    reader.onerror = () => reject(new Error(`Unable to read ${file.name}.`));
    reader.readAsDataURL(file);
  });
}

function icon(className: string): HTMLSpanElement {
  const span = document.createElement("span");
  span.className = `ui-icon ${className}`;
  span.setAttribute("aria-hidden", "true");
  return span;
}

async function openAttachmentPreview(attachment: AttachmentPreview): Promise<void> {
  const dialog = document.createElement("dialog");
  dialog.className = "attachment-preview-dialog";
  dialog.setAttribute("aria-label", attachment.filename);
  dialog.setAttribute("aria-modal", "true");

  const close = document.createElement("button");
  close.type = "button";
  close.className = "attachment-preview-close";
  close.setAttribute("aria-label", "Close preview");
  close.append(icon("icon-input-x"));
  close.onclick = () => dialog.close();

  const body = document.createElement("div");
  body.className = "attachment-preview-body";
  body.textContent = "Loading preview?";
  dialog.append(close, body);
  dialog.addEventListener("click", (event) => {
    if (event.target === dialog) dialog.close();
  });
  // Escape belongs to this dialog instead of also dismissing an underlying sidebar.
  dialog.addEventListener("keydown", (event) => {
    if (event.key !== "Escape") return;
    event.stopPropagation();
    event.preventDefault();
    dialog.close();
  });
  dialog.addEventListener("close", () => dialog.remove(), { once: true });
  document.body.append(dialog);
  dialog.showModal();

  if (!attachment.load || !canPreviewAttachment(attachment.mimeType)) {
    body.textContent = attachment.filename;
    return;
  }

  try {
    const src = await attachment.load();
    if (!dialog.open) return;
    if (attachment.mimeType.toLowerCase() === "text/plain") {
      const text = document.createElement("pre");
      text.textContent = new TextDecoder().decode(
        Uint8Array.from(atob(src.slice(src.indexOf(",") + 1)), (char) => char.charCodeAt(0)),
      );
      body.replaceChildren(text);
      return;
    }
    const media = isPreviewImage(attachment.mimeType)
      ? document.createElement("img")
      : document.createElement(attachment.mimeType.startsWith("video/") ? "video" : "audio");
    if (media instanceof HTMLImageElement) media.alt = attachment.filename;
    else media.controls = true;
    media.onerror = () => {
      body.textContent = "Unable to display this attachment.";
    };
    media.src = src;
    body.replaceChildren(media);
  } catch (error) {
    body.textContent = error instanceof Error ? error.message : String(error);
  }
}

export function createAttachmentThumbnail(attachment: AttachmentPreview): HTMLButtonElement {
  const button = document.createElement("button");
  button.type = "button";
  button.className = "attachment-thumbnail";
  button.setAttribute("aria-label", `Preview ${attachment.filename}`);
  button.append(icon("icon-input-file"));
  button.onclick = () => void openAttachmentPreview(attachment);

  const isImage = isPreviewImage(attachment.mimeType);
  const isVideo = /^video\/(mp4|webm|ogg)$/i.test(attachment.mimeType);
  if (attachment.load && (isImage || isVideo)) {
    const load = attachment.load;
    // Defer until the row has been mounted. Detached rows can be replaced during streaming.
    requestAnimationFrame(() => {
      if (!button.isConnected) return;
      void load()
        .then((src) => {
          if (!button.isConnected) return;
          if (isImage) {
            const image = document.createElement("img");
            image.alt = "";
            image.onerror = () => image.remove();
            image.src = src;
            button.append(image);
          } else {
            const video = document.createElement("video");
            video.muted = true;
            video.preload = "auto";
            video.setAttribute("aria-hidden", "true");
            video.onerror = () => video.remove();
            video.addEventListener("loadeddata", () => video.classList.add("has-frame"), {
              once: true,
            });
            video.src = src;
            button.append(video);
          }
        })
        .catch(() => {
          /* The file icon remains available if the preview cannot be loaded. */
        });
    });
  }
  return button;
}

export function createDraftAttachmentTile(
  attachment: AttachmentPreview,
  remove: () => void,
): HTMLElement {
  const tile = document.createElement("div");
  tile.className = "attachment-tile";
  const removeButton = document.createElement("button");
  removeButton.type = "button";
  removeButton.className = "attachment-tile-remove";
  removeButton.setAttribute("aria-label", `Remove ${attachment.filename}`);
  removeButton.append(icon("icon-input-x"));
  removeButton.onclick = remove;
  tile.append(createAttachmentThumbnail(attachment), removeButton);
  return tile;
}
