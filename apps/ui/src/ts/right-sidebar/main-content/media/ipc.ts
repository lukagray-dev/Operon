/** Only persisted references can request media bytes. In particular,
 * view_media tool arguments can refer to files that failed to load.
 */
import { getRpc } from "../../../shared/rpc.js";
import type { ContentBlock, SessionBundle } from "../../../shared/types.js";

export type MediaRef = Extract<ContentBlock, { type: "media_ref" }>;

export async function listSessionMedia(sessionId: string): Promise<MediaRef[]> {
  const { session } = await getRpc().call<{ session: SessionBundle }>("session.get", {
    session_id: sessionId,
  });
  const refs = new Map<string, MediaRef>();
  for (const message of session.messages) {
    for (const block of message.content) {
      if (block.type === "media_ref") refs.set(block.media_id, block);
    }
  }
  return Array.from(refs.values());
}

export function canPreviewMedia(mime: string): boolean {
  return /^image\/(?:png|jpeg|gif|webp|avif|bmp)$/i.test(mime);
}

export async function previewSessionImage(sessionId: string, mediaId: string): Promise<string> {
  const data = await getRpc().call<{ mime_type: string; data_base64: string }>("viewer.media", {
    session_id: sessionId,
    media_id: mediaId,
  });
  if (!canPreviewMedia(data.mime_type)) throw new Error("Unsupported preview format.");
  return "data:" + data.mime_type + ";base64," + data.data_base64;
}
