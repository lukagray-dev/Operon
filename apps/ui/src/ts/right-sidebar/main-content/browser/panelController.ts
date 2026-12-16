import { getRpc } from "../../../shared/rpc.js";
import { browserCall, type BrowserDownload } from "./ipc.js";

export type PanelView = "downloads" | "site" | "security" | "data" | "permissions";
export interface SiteInfo {
  origin: string;
  security?: {
    state: string;
    certificate?: {
      subject?: string;
      issuer?: string;
      validTo?: number;
      protocol?: string;
      error?: string | null;
    } | null;
  };
  permissions: { name: string; state: string }[] | null;
}
export interface PanelModel {
  token: number;
  view: PanelView;
  url: string;
  downloads: BrowserDownload[];
  site?: SiteInfo;
  busy?: boolean;
  message?: string;
  light: boolean;
}

interface PanelAction {
  token: number;
  action: string;
  id?: number;
}

let nextToken = 0;
let queue = Promise.resolve();

/**
 * Native chrome anchors to its toolbar button in app-window coordinates.
 * Clamp it to the sidebar so even a narrow pane keeps the close button visible.
 */
export function panelBounds(
  sidebar: { left: number; right: number; bottom: number },
  anchor: { left: number; right: number; bottom: number },
  height: number,
  align: "left" | "right",
  scale: number,
): { x: number; y: number; width: number; height: number } {
  const inset = 6;
  const width = Math.min(352, Math.max(1, sidebar.right - sidebar.left - 2 * inset));
  const y = anchor.bottom + 7;
  const x = Math.max(
    sidebar.left + inset,
    Math.min(align === "left" ? anchor.left : anchor.right - width, sidebar.right - width - inset),
  );
  return {
    x: Math.max(0, Math.round(x * scale)),
    y: Math.max(0, Math.round(y * scale)),
    width: Math.max(1, Math.round(width * scale)),
    height: Math.max(1, Math.round(Math.min(height, sidebar.bottom - y - inset) * scale)),
  };
}

/** Only the toolbar state owns site actions and the currently selected URL. */
export function createBrowserPanels(
  tabId: string,
  toolbar: HTMLElement,
  activeUrl: () => string,
  signal: AbortSignal,
): {
  toggle: (anchor: HTMLButtonElement, view: "site" | "downloads") => void;
  dismiss: (focus?: boolean) => void;
  refresh: () => void;
} {
  let panel: PanelModel | null = null;
  let anchor: HTMLButtonElement | null = null;
  let lastFrame = "";
  let request = 0;

  function close(focus = false): void {
    if (!panel) return;
    const button = anchor;
    panel = null;
    anchor = null;
    lastFrame = "";
    request++;
    button?.setAttribute("aria-expanded", "false");
    queue = queue
      .then(() => browserCall("panel_close"))
      .then(() => {
        if (focus && !panel) button?.focus();
      })
      .catch(console.warn);
  }

  function refresh(): void {
    if (!panel || !anchor) return;
    if (
      !toolbar.isConnected ||
      !toolbar.getClientRects().length ||
      (panel.view !== "downloads" && panel.url !== activeUrl())
    ) {
      close();
      return;
    }
    const sidebar = toolbar.closest(".right-sidebar")?.getBoundingClientRect();
    const button = anchor.getBoundingClientRect();
    if (!sidebar || sidebar.width < 1) {
      close();
      return;
    }
    const height =
      panel.view === "downloads"
        ? Math.min(300, panel.downloads.length ? 49 + 42 * panel.downloads.length + 7 : 111)
        : panel.view === "site"
          ? 202
          : panel.view === "permissions"
            ? 265
            : panel.view === "security" && panel.site?.security?.certificate
              ? 265
              : 205;
    const bounds = panelBounds(
      sidebar,
      button,
      height,
      panel.view === "downloads" ? "right" : "left",
      window.devicePixelRatio || 1,
    );
    const params = { bounds, model: { ...panel } };
    const frame = JSON.stringify(params);
    if (lastFrame === frame) return;
    lastFrame = frame;
    queue = queue
      .then(async () => {
        if (lastFrame === frame) await browserCall("panel", params);
      })
      .catch((error: unknown) => {
        if (lastFrame === frame) {
          console.warn("Browser panel failed to open.", error);
          close();
        }
      });
  }

  async function load(): Promise<void> {
    const selected = panel;
    if (!selected) return;
    const generation = ++request;
    try {
      if (selected.view === "downloads") {
        const items = await browserCall<BrowserDownload[]>("downloads");
        if (selected === panel && generation === request) selected.downloads = items;
      } else {
        const site = await browserCall<SiteInfo>("site_info", { tabId, url: selected.url });
        if (selected === panel && generation === request) selected.site = site;
      }
    } catch (error) {
      if (selected === panel && generation === request)
        selected.message =
          error instanceof Error ? error.message : "Browser information is unavailable.";
    }
    if (selected === panel && generation === request) refresh();
  }

  function toggle(control: HTMLButtonElement, view: "site" | "downloads"): void {
    const wasOpen = anchor === control;
    close();
    const url = activeUrl();
    if (wasOpen || (view === "site" && !url)) return;
    anchor = control;
    control.setAttribute("aria-expanded", "true");
    panel = {
      token: ++nextToken,
      view,
      url,
      downloads: [],
      light: getComputedStyle(document.documentElement).colorScheme === "light",
    };
    refresh();
    void load();
  }

  async function onAction({ action, token, id }: PanelAction): Promise<void> {
    const selected = panel;
    if (!selected || token !== selected.token) return;
    if (action === "close" || action === "dismiss") {
      close(action === "close");
      return;
    }
    if (action === "reveal" && selected.view === "downloads" && id !== undefined) {
      try {
        await browserCall("reveal", { id });
      } catch (error) {
        if (panel === selected) {
          selected.message =
            error instanceof Error ? error.message : "The download location is unavailable.";
          refresh();
        }
      }
      return;
    }
    if (selected.view === "downloads") return;
    switch (action) {
      case "back":
        selected.view = "site";
        break;
      case "security":
      case "data":
      case "permissions":
        selected.view = action;
        break;
      case "clear": {
        if (selected.view !== "data" || selected.busy) return;
        selected.busy = true;
        selected.message = undefined;
        refresh();
        try {
          await browserCall("clear_site_data", { tabId, url: selected.url });
          selected.message = "Cookies and site data cleared.";
        } catch (error) {
          selected.message =
            error instanceof Error ? error.message : "Site data could not be cleared.";
        } finally {
          selected.busy = false;
          if (panel === selected) refresh();
        }
        return;
      }
      default:
        return;
    }
    refresh();
  }

  const unlisten = getRpc().onNotification<PanelAction>(
    "browser.panel_action",
    (action) => void onAction(action),
  );
  signal.addEventListener(
    "abort",
    () => {
      unlisten();
      close();
    },
    { once: true },
  );
  document.addEventListener(
    "operon-browser-downloads",
    () => {
      if (panel?.view === "downloads") void load();
    },
    { signal },
  );
  document.addEventListener("operon-browser-suspend", () => close(), { signal });
  document.addEventListener(
    "pointerdown",
    (event) => {
      if (event.target instanceof Node && anchor && !anchor.contains(event.target)) close();
    },
    { signal },
  );
  window.addEventListener("resize", refresh, { signal });

  return { toggle, dismiss: close, refresh };
}
