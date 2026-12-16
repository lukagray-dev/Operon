/** Uploaded media rows are identical in Summary and the Right Sidebar. */
import { refreshSessionMessages } from "../../../main-content/messages/messages.js";
import { messagesState } from "../../../main-content/messages/shared/state.js";
import type { SummaryMediaItem } from "../../../main-content/summary-panel/types.js";
import { createAttachmentThumbnail } from "../../../shared/attachmentPreview.js";
import { appState } from "../../../shared/state.js";
import { deleteSessionAttachment, sessionAttachment } from "./ipc.js";

const pendingRemovals = new Set<string>();

export function createSessionMediaRow(sessionId: string, item: SummaryMediaItem): HTMLElement {
  const row = document.createElement("div");
  row.className = "session-media-row";
  row.append(
    createAttachmentThumbnail(
      sessionAttachment(sessionId, item.mediaId, item.filename, item.mimeType),
    ),
  );

  const name = document.createElement("span");
  name.className = "right-sidebar-item-title";
  name.textContent = item.filename;
  name.title = item.filename;
  row.append(name);

  if (!item.mediaId.startsWith("med_opt_") && !messagesState.getIsReadOnly()) {
    const button = document.createElement("button");
    button.type = "button";
    button.className = "right-sidebar-topbar-btn";
    button.setAttribute("aria-label", `Delete ${item.filename} from session`);
    const icon = document.createElement("span");
    icon.className = "ui-icon icon-summary-media-delete";
    icon.setAttribute("aria-hidden", "true");
    button.append(icon);
    const error = document.createElement("span");
    error.className = "session-media-error";
    error.setAttribute("role", "status");
    const key = JSON.stringify([sessionId, item.mediaId]);
    button.disabled = appState.getActiveStreamingSessionId() === sessionId;
    button.onclick = async () => {
      if (pendingRemovals.has(key)) return;
      pendingRemovals.add(key);
      button.disabled = true;
      try {
        await deleteSessionAttachment(sessionId, item.mediaId);
        if (appState.getActiveSessionId() === sessionId) await refreshSessionMessages(sessionId);
      } catch (failure) {
        error.textContent = failure instanceof Error ? failure.message : String(failure);
      } finally {
        pendingRemovals.delete(key);
        button.disabled = false;
      }
    };
    row.append(button, error);
  }

  return row;
}
