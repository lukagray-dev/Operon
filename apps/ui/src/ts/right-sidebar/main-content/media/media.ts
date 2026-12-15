/** Session media is loaded on entry. Only expanding an image requests its
 * bytes, so opening a long conversation does not decode every attachment.
 */
import { formatMediaSizeLabel } from "../../../main-content/summary-panel/state.js";
import { canPreviewMedia, listSessionMedia, previewSessionImage, type MediaRef } from "./ipc.js";

function mediaRow(sessionId: string, media: MediaRef): HTMLElement {
  const canPreview = canPreviewMedia(media.mime_type);
  const row = document.createElement(canPreview ? "details" : "div");
  const header = document.createElement(canPreview ? "summary" : "div");
  header.textContent = media.filename;
  const meta = document.createElement("div");
  meta.className = "right-sidebar-empty-hint";
  meta.textContent = media.mime_type + " · " + (formatMediaSizeLabel(media.size_bytes) || "0 B");
  header.append(meta);
  row.append(header);
  if (row instanceof HTMLDetailsElement) {
    const preview = document.createElement("div");
    row.append(preview);
    row.addEventListener("toggle", async () => {
      if (!row.open || preview.childElementCount) return;
      const image = document.createElement("img");
      image.alt = media.filename;
      image.addEventListener("error", () => (preview.textContent = "Unable to decode image."));
      preview.replaceChildren(image);
      try {
        const src = await previewSessionImage(sessionId, media.media_id);
        if (image.isConnected) image.src = src;
      } catch (error) {
        preview.textContent = String(error);
      }
    });
  }
  return row;
}

export function renderMediaView(
  container: HTMLElement,
  sessionId: string | null,
  refresh: boolean,
): void {
  const existing = container.querySelector<HTMLElement>(".right-sidebar-media");
  if (!refresh && existing && existing.dataset.session === sessionId) return;
  const list = document.createElement("section");
  list.className = "right-sidebar-media";
  list.dataset.session = sessionId ?? "";
  list.textContent = sessionId
    ? "Loading attachments…"
    : "Open a conversation to view its attachments.";
  container.replaceChildren(list);
  if (!sessionId) return;
  void listSessionMedia(sessionId)
    .then((items) => {
      // The old list becomes detached on tab or session switches.
      if (!list.isConnected) return;
      if (!items.length) list.textContent = "No media in this conversation.";
      else list.replaceChildren(...items.map((media) => mediaRow(sessionId, media)));
    })
    .catch((error) => {
      list.textContent = String(error);
      const retry = document.createElement("button");
      retry.type = "button";
      retry.className = "right-sidebar-action-row";
      retry.textContent = "Retry";
      retry.onclick = () => renderMediaView(container, sessionId, true);
      list.append(retry);
    });
}
