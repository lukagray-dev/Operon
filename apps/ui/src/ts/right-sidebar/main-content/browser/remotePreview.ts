/**
 * Remote Browser Preview & Desktop Frame Publisher
 * (`apps/ui/src/ts/right-sidebar/main-content/browser/remotePreview.ts`).
 *
 * - On **Mobile** (connected to a Desktop host): renders a live JPEG preview `<img>`
 *   inside `.browser-viewport`, subscribes via `browser.remote_subscribe`, and forwards
 *   tap-to-click and scroll input back to Desktop's real built-in WebView.
 * - On **Desktop** (while controlled): listens for `browser.remote_subscribe`, captures
 *   throttled downscaled JPEG frames (~2 fps, max 960px wide) using native `<canvas>`,
 *   and pushes them over `remote.live_event` (`kind: "browser_frame"`, coalesced
 *   latest-frame-wins on the WebRTC sender so RPCs never stall).
 */

import { sendRemoteLiveEventIpc } from "../../../remote/ipc.js";
import { getRpc } from "../../../shared/rpc.js";
import { appState } from "../../../shared/state.js";
import { browserCall } from "./ipc.js";

export interface RemoteBrowserFramePayload {
  url: string;
  title: string;
  mime_type: string;
  data_base64: string;
  width: number;
  height: number;
  ts: number;
}

const FRAME_INTERVAL_MS = 450;
const PREVIEW_MAX_WIDTH = 960;
const PREVIEW_JPEG_QUALITY = 0.62;

let activePreviewTabId: string | null = null;
let previewImgEl: HTMLImageElement | null = null;
let previewStatusEl: HTMLElement | null = null;
let lastFrameUrl = "";
let scrollAccumY = 0;
let scrollSendTimer: number | undefined;
let lastTouchY: number | null = null;

// Desktop publisher state
let hostPublisherStarted = false;
const hostSubscribedTabs = new Map<string, number>();

/** Returns `true` when Mobile is operating a remote Desktop host's built-in browser. */
export function isRemoteDesktopBrowser(): boolean {
  return (
    appState.getHostKind() === "mobile" &&
    appState.getRemoteStatus().connected &&
    appState.getEffectiveHostKind() === "desktop"
  );
}

function flushScrollDelta(tabId: string): void {
  if (scrollSendTimer !== undefined) {
    window.clearTimeout(scrollSendTimer);
    scrollSendTimer = undefined;
  }
  const delta = Math.round(scrollAccumY);
  scrollAccumY = 0;
  if (delta === 0) return;
  void browserCall("remote_input", { tabId, kind: "scroll", delta_y: delta }).catch(() => {});
}

function queueScrollDelta(tabId: string, deltaY: number): void {
  scrollAccumY += deltaY;
  if (scrollSendTimer !== undefined) return;
  scrollSendTimer = window.setTimeout(() => flushScrollDelta(tabId), 80);
}

/** Mounts the live interactive preview image on Mobile for `tabId`. */
export function renderRemoteBrowserPreview(
  container: HTMLElement,
  tabId: string,
  initialUrl?: string,
): void {
  if (activePreviewTabId && activePreviewTabId !== tabId) {
    void browserCall("remote_subscribe", { tabId: activePreviewTabId, enabled: false }).catch(
      () => {},
    );
  }
  const entering = activePreviewTabId !== tabId;
  activePreviewTabId = tabId;

  let viewport = container.querySelector<HTMLElement>(".browser-viewport.is-remote-preview");
  if (!viewport) {
    viewport = document.createElement("div");
    viewport.className = "browser-viewport is-remote-preview";
    viewport.style.position = "relative";
    viewport.style.overflow = "hidden";
    viewport.style.display = "flex";
    viewport.style.alignItems = "center";
    viewport.style.justifyContent = "center";

    const img = document.createElement("img");
    img.className = "browser-remote-preview-img";
    img.alt = "Remote Desktop Browser Preview";
    img.draggable = false;
    img.style.width = "100%";
    img.style.height = "100%";
    img.style.objectFit = "contain";
    img.style.cursor = "pointer";
    img.style.touchAction = "none";

    img.addEventListener("click", (event) => {
      const targetTab = activePreviewTabId;
      if (!targetTab) return;
      const rect = img.getBoundingClientRect();
      if (rect.width <= 0 || rect.height <= 0) return;
      const xRatio = Math.max(0, Math.min(1, (event.clientX - rect.left) / rect.width));
      const yRatio = Math.max(0, Math.min(1, (event.clientY - rect.top) / rect.height));
      void browserCall("remote_input", {
        tabId: targetTab,
        kind: "click",
        x_ratio: xRatio,
        y_ratio: yRatio,
      }).catch(() => {});
    });

    img.addEventListener(
      "wheel",
      (event) => {
        const targetTab = activePreviewTabId;
        if (!targetTab) return;
        event.preventDefault();
        queueScrollDelta(targetTab, event.deltaY);
      },
      { passive: false },
    );

    img.addEventListener(
      "touchstart",
      (event) => {
        if (event.touches.length === 1) {
          lastTouchY = event.touches[0].clientY;
        }
      },
      { passive: true },
    );

    img.addEventListener(
      "touchmove",
      (event) => {
        const targetTab = activePreviewTabId;
        if (!targetTab || event.touches.length !== 1 || lastTouchY === null) return;
        const nextY = event.touches[0].clientY;
        const delta = lastTouchY - nextY;
        lastTouchY = nextY;
        if (Math.abs(delta) > 2) {
          queueScrollDelta(targetTab, delta * 2);
        }
      },
      { passive: true },
    );

    img.addEventListener(
      "touchend",
      () => {
        lastTouchY = null;
      },
      { passive: true },
    );

    const status = document.createElement("div");
    status.className = "browser-viewport-message";
    status.setAttribute("role", "status");
    status.textContent = initialUrl
      ? `Streaming live preview for ${initialUrl}...`
      : "Enter an address above to open on Desktop.";

    viewport.append(img, status);
    container.replaceChildren(viewport);
    previewImgEl = img;
    previewStatusEl = status;
  }

  if (entering) {
    lastFrameUrl = "";
    if (previewStatusEl) {
      previewStatusEl.hidden = false;
      previewStatusEl.textContent = initialUrl
        ? `Streaming live preview for ${initialUrl}...`
        : "Enter an address above to open on Desktop.";
    }
    void browserCall("remote_subscribe", { tabId, enabled: true }).catch(() => {});
  }
}

/** Stops live frame subscription when Mobile leaves or closes a remote Browser tab. */
export function suspendRemoteBrowserPreview(): void {
  if (!activePreviewTabId) return;
  const tabId = activePreviewTabId;
  activePreviewTabId = null;
  if (scrollSendTimer !== undefined) {
    window.clearTimeout(scrollSendTimer);
    scrollSendTimer = undefined;
  }
  scrollAccumY = 0;
  void browserCall("remote_subscribe", { tabId, enabled: false }).catch(() => {});
}

/** Applies an incoming coalesced JPEG preview frame pushed from Desktop. */
export function applyRemoteBrowserFrame(
  tabId: string | null | undefined,
  frame: RemoteBrowserFramePayload,
  onMetaUpdate?: (tabId: string, url: string, title: string) => void,
): void {
  if (!tabId || !frame.data_base64) return;
  if (onMetaUpdate) {
    onMetaUpdate(tabId, frame.url, frame.title);
  }
  if (activePreviewTabId !== tabId || !previewImgEl) return;
  const mime = frame.mime_type === "image/png" ? "image/png" : "image/jpeg";
  previewImgEl.src = `data:${mime};base64,${frame.data_base64}`;
  lastFrameUrl = frame.url;
  if (previewStatusEl) {
    previewStatusEl.hidden = true;
  }
}

/** Returns the last frame URL shown inside Mobile's live preview. */
export function getActiveRemotePreviewUrl(): string {
  return lastFrameUrl;
}

async function encodePreviewJpeg(pngBase64: string): Promise<{
  data_base64: string;
  mime_type: string;
  width: number;
  height: number;
}> {
  const raw = Uint8Array.from(atob(pngBase64), (b) => b.charCodeAt(0));
  const bitmap = await createImageBitmap(new Blob([raw], { type: "image/png" }));
  try {
    const scale = Math.min(1, PREVIEW_MAX_WIDTH / Math.max(1, bitmap.width));
    const width = Math.max(1, Math.round(bitmap.width * scale));
    const height = Math.max(1, Math.round(bitmap.height * scale));
    const canvas = document.createElement("canvas");
    canvas.width = width;
    canvas.height = height;
    const ctx = canvas.getContext("2d");
    if (!ctx) {
      return {
        data_base64: pngBase64,
        mime_type: "image/png",
        width: bitmap.width,
        height: bitmap.height,
      };
    }
    ctx.drawImage(bitmap, 0, 0, width, height);
    const dataUrl = canvas.toDataURL("image/jpeg", PREVIEW_JPEG_QUALITY);
    const base64 = dataUrl.split(",")[1] ?? "";
    if (!base64) {
      return {
        data_base64: pngBase64,
        mime_type: "image/png",
        width: bitmap.width,
        height: bitmap.height,
      };
    }
    return { data_base64: base64, mime_type: "image/jpeg", width, height };
  } finally {
    bitmap.close();
  }
}

function stopHostTabPublisher(tabId: string): void {
  const timer = hostSubscribedTabs.get(tabId);
  if (timer !== undefined) {
    window.clearInterval(timer);
    hostSubscribedTabs.delete(tabId);
  }
}

function startHostTabPublisher(
  tabId: string,
  getTabMeta: (id: string) => { url: string; title: string },
): void {
  if (hostSubscribedTabs.has(tabId)) return;
  let capturing = false;
  const tick = async () => {
    if (capturing) return;
    if (!appState.getRemoteControlled()) {
      stopHostTabPublisher(tabId);
      return;
    }
    capturing = true;
    try {
      const cap = await browserCall<{ data: string; size: number; url: string }>("screenshot", {
        tabId,
      });
      if (!cap.data) return;
      const encoded = await encodePreviewJpeg(cap.data);
      const meta = getTabMeta(tabId);
      const payload: RemoteBrowserFramePayload = {
        url: cap.url || meta.url,
        title: meta.title,
        mime_type: encoded.mime_type,
        data_base64: encoded.data_base64,
        width: encoded.width,
        height: encoded.height,
        ts: Date.now(),
      };
      await sendRemoteLiveEventIpc({
        kind: "browser_frame",
        target: tabId,
        value: payload,
        origin: "host",
      });
    } catch {
      // Tab may be navigating, loading, or closed — retry on next tick.
    } finally {
      capturing = false;
    }
  };

  void tick();
  const timer = window.setInterval(() => void tick(), FRAME_INTERVAL_MS);
  hostSubscribedTabs.set(tabId, timer);
}

/** Registers Desktop's listener for `browser.remote_subscribe` to stream live frames to Mobile. */
export function initRemoteBrowserHostPublisher(
  getTabMeta: (tabId: string) => { url: string; title: string },
): void {
  if (hostPublisherStarted || appState.getHostKind() !== "desktop") return;
  hostPublisherStarted = true;

  getRpc().onNotification<{ tabId?: string; enabled?: boolean }>(
    "browser.remote_subscribe",
    (params) => {
      const tabId = params?.tabId;
      if (!tabId) return;
      if (params?.enabled) {
        startHostTabPublisher(tabId, getTabMeta);
      } else {
        stopHostTabPublisher(tabId);
      }
    },
  );

  appState.subscribe((snap) => {
    if (!snap.remoteControlled && hostSubscribedTabs.size > 0) {
      for (const tabId of [...hostSubscribedTabs.keys()]) {
        stopHostTabPublisher(tabId);
      }
    }
  });
}
