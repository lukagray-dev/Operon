/** Load publisher artwork without handing arbitrary remote URLs to the WebView. */

import { loadMcpIconIpc } from "./ipc.js";

const icons = new Map<string, Promise<string | null>>();
const pending: (() => Promise<void>)[] = [];
let active = 0;

/** Allow only the bounded image encodings understood by the daemon. */
export function isConnectorImage(data: string): boolean {
  return (
    data.length <= 176_000 &&
    /^data:image\/(?:png|jpeg|gif|webp|svg\+xml);base64,[A-Za-z0-9+/]+={0,2}$/.test(data)
  );
}

function fetchIcon(url: string): Promise<string | null> {
  const cached = icons.get(url);
  if (cached) return cached;
  const result = new Promise<string | null>((resolve) => {
    pending.push(async () => {
      const data = await loadMcpIconIpc(url).catch(() => null);
      resolve(data && isConnectorImage(data) ? data : null);
    });
    pump();
  });
  if (icons.size >= 128) {
    const oldest = icons.keys().next().value;
    if (oldest) icons.delete(oldest);
  }
  icons.set(url, result);
  return result;
}

function pump(): void {
  // Registry pages can render many rows at once. Reuse duplicate artwork and
  // leave capacity for browsing and other Settings requests.
  while (pending.length && active < 4) {
    const next = pending.shift()!;
    active++;
    void next().finally(() => {
      active--;
      pump();
    });
  }
}

export function createConnectorArtwork(artwork?: string): HTMLSpanElement {
  const tile = document.createElement("span");
  tile.className = "settings-directory-identity";
  tile.setAttribute("aria-hidden", "true");
  const fallback = document.createElement("span");
  fallback.className = "ui-icon icon-settings-connectors";
  tile.append(fallback);
  if (!artwork) return tile;

  const show = (src: string) => {
    // SVG is used only as an image, so its original colors are preserved
    // without inserting any publisher markup into the settings document.
    const image = document.createElement("img");
    image.className = "connector-artwork";
    image.alt = "";
    image.decoding = "async";
    image.hidden = true;
    image.onload = () => {
      fallback.remove();
      image.hidden = false;
    };
    image.onerror = () => image.remove();
    image.src = src;
    tile.append(image);
  };
  if (isConnectorImage(artwork)) show(artwork);
  else if (artwork.startsWith("https://")) {
    queueMicrotask(() => {
      if (!tile.isConnected) return;
      void fetchIcon(artwork).then((data) => {
        if (data && tile.isConnected) show(data);
      });
    });
  }
  return tile;
}
