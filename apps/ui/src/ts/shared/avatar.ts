/**
 * Avatar URL resolver (`apps/ui/src/ts/shared/avatar.ts`).
 *
 * On Desktop (Edge WebView2), loading `https://lh3.googleusercontent.com/...`
 * directly in an `<img>` triggers WebView2 Tracking Prevention storage-access
 * warnings. Proxying `*.googleusercontent.com` avatars through `shell.fetch_avatar`
 * returns a cached `data:` URI so the avatar renders cleanly with zero console noise.
 */

import { getRpc } from "./rpc.js";
import type { HostKind } from "./types.js";

const avatarCache = new Map<string, string>();
const inFlight = new Map<string, Promise<string>>();

function isGoogleUserContentUrl(raw: string): boolean {
  try {
    const parsed = new URL(raw);
    return parsed.protocol === "https:" && parsed.hostname.endsWith(".googleusercontent.com");
  } catch {
    return false;
  }
}

/** Resolves an avatar URL, proxying Google CDN avatars to `data:` URIs on Desktop. */
export async function resolveSafeAvatarUrl(
  rawUrl: string | null | undefined,
  host: HostKind,
  fallbackUrl: string,
): Promise<string> {
  const trimmed = rawUrl?.trim() ?? "";
  if (!trimmed) {
    return fallbackUrl;
  }
  if (host !== "desktop" || !isGoogleUserContentUrl(trimmed)) {
    return trimmed;
  }

  const cached = avatarCache.get(trimmed);
  if (cached) {
    return cached;
  }

  const existing = inFlight.get(trimmed);
  if (existing) {
    return existing;
  }

  const promise = getRpc()
    .call<{ data_url: string }>("shell.fetch_avatar", { url: trimmed })
    .then((res) => {
      const dataUrl = res?.data_url?.startsWith("data:image/") ? res.data_url : fallbackUrl;
      avatarCache.set(trimmed, dataUrl);
      return dataUrl;
    })
    .catch(() => fallbackUrl)
    .finally(() => {
      inFlight.delete(trimmed);
    });

  inFlight.set(trimmed, promise);
  return promise;
}
