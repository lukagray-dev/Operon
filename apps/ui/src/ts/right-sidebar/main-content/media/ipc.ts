/** Read uploaded media from its owning session. Both panels share an in-flight
 * request and keep a small cache so transcript updates do not reload thumbnails.
 */
import { canPreviewAttachment, type AttachmentPreview } from "../../../shared/attachmentPreview.js";
import { getRpc } from "../../../shared/rpc.js";

const cache = new Map<string, Promise<string>>();
const cacheKey = (sessionId: string, mediaId: string) => JSON.stringify([sessionId, mediaId]);

export function sessionAttachment(
  sessionId: string,
  mediaId: string,
  filename: string,
  mimeType: string,
): AttachmentPreview {
  return {
    filename,
    mimeType,
    load:
      canPreviewAttachment(mimeType) && !mediaId.startsWith("med_opt_")
        ? () => loadSessionAttachment(sessionId, mediaId)
        : undefined,
  };
}

function loadSessionAttachment(sessionId: string, mediaId: string): Promise<string> {
  const key = cacheKey(sessionId, mediaId);
  const cached = cache.get(key);
  if (cached) {
    cache.delete(key);
    cache.set(key, cached);
    return cached;
  }
  const task = getRpc()
    .call<{ mime_type: string; data_base64: string }>("session.media_read", {
      session_id: sessionId,
      media_id: mediaId,
    })
    .then(({ mime_type, data_base64 }) => {
      if (!canPreviewAttachment(mime_type)) throw new Error("Unsupported preview format.");
      if (data_base64.length > 2 * 1024 * 1024 && cache.get(key) === task) cache.delete(key);
      return `data:${mime_type};base64,${data_base64}`;
    })
    .catch((error) => {
      if (cache.get(key) === task) cache.delete(key);
      throw error;
    });
  cache.set(key, task);
  if (cache.size > 24) {
    const oldest = cache.keys().next().value;
    if (oldest) cache.delete(oldest);
  }
  return task;
}

export async function deleteSessionAttachment(sessionId: string, mediaId: string): Promise<void> {
  await getRpc().call("session.media_delete", { session_id: sessionId, media_id: mediaId });
  cache.delete(cacheKey(sessionId, mediaId));
}
