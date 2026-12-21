import {
  appendBrowserComment,
  appendBrowserScreenshot,
} from "../../../main-content/input/input.js";
import { getRpc } from "../../../shared/rpc.js";
import { appState } from "../../../shared/state.js";
import { rightSidebarState } from "../../state.js";
import { resolveBrowserAddress } from "./address.js";
import { browserCall, type BrowserPage } from "./ipc.js";
import {
  initRemoteBrowserHostPublisher,
  isRemoteDesktopBrowser,
  renderRemoteBrowserPreview,
  suspendRemoteBrowserPreview,
} from "./remotePreview.js";

interface Tab {
  page: BrowserPage | null;
  error: string;
  inspect: boolean;
  pickerRequest: number;
  revision: number;
}

const tabs = new Map<string, Tab>();
let current: string | null = null;
let viewport: HTMLElement | null = null;
let message: HTMLElement | null = null;
let started = false;
let layoutFrame = 0;
let layoutKey = "";
let layoutQueue = Promise.resolve();
let polling = false;
let draftRevision = 0;

export function browserTab(id: string): Tab {
  let tab = tabs.get(id);
  if (!tab) {
    tab = { page: null, error: "", inspect: false, pickerRequest: 0, revision: 0 };
    tabs.set(id, tab);
  }
  return tab;
}

function publish(): void {
  if (message && current) {
    const tab = browserTab(current);
    const text =
      tab.error || tab.page?.error || (!tab.page?.url ? "Enter an address or search above." : "");
    if (message.textContent !== text) message.textContent = text;
    viewport?.classList.toggle("has-error", !!tab.page?.error);
  }
  document.dispatchEvent(new Event("operon-browser-change"));
}

function fail(id: string, err: unknown): void {
  if (!tabs.has(id)) return;
  browserTab(id).error = err instanceof Error ? err.message : String(err);
  publish();
}

async function poll(): Promise<void> {
  const id = current;
  if (!id || polling || !browserTab(id).page) return;
  polling = true;
  const revision = browserTab(id).revision;
  try {
    const page = await browserCall<BrowserPage>("state", { tabId: id });
    const tab = tabs.get(id);
    if (!tab || revision !== tab.revision) return;
    if (tab.page?.url !== page.url) {
      tab.revision++;
      tab.pickerRequest++;
      tab.inspect = false;
    }
    tab.page = page;
    rightSidebarState.updateTabTitle(id, page.title.trim().slice(0, 120) || "Browser");
    publish();
  } catch (error) {
    if (current === id) fail(id, error);
  } finally {
    polling = false;
  }
}

/** Coalesce layout updates and serialize them so stale bounds can't reshow a hidden page. */
function scheduleLayout(): void {
  if (isRemoteDesktopBrowser()) return;
  if (layoutFrame) return;
  layoutFrame = requestAnimationFrame(() => {
    layoutFrame = 0;
    const id = current;
    const rect = viewport?.getBoundingClientRect();
    const popover =
      document.documentElement.dataset.view === "settings" ||
      Array.from(
        document.querySelectorAll(
          ".dialog-overlay, [aria-modal='true'], [role='menu'], .input-popover",
        ),
      ).some((overlay) => {
        if (
          !rect ||
          !overlay.getClientRects().length ||
          getComputedStyle(overlay).visibility === "hidden"
        )
          return false;
        const cover = overlay.getBoundingClientRect();
        return (
          cover.left < rect.right &&
          cover.right > rect.left &&
          cover.top < rect.bottom &&
          cover.bottom > rect.top
        );
      });
    if (popover && id) document.dispatchEvent(new Event("operon-browser-suspend"));
    const dpr = window.devicePixelRatio || 1;
    const visible =
      id &&
      rect &&
      rect.width > 0 &&
      rect.height > 0 &&
      !popover &&
      browserTab(id).page &&
      !browserTab(id).page?.error;
    const bounds =
      visible && rect
        ? {
            x: Math.max(0, Math.round(rect.left * dpr)),
            y: Math.max(0, Math.round(rect.top * dpr)),
            width: Math.round(rect.right * dpr) - Math.round(rect.left * dpr),
            height: Math.round(rect.bottom * dpr) - Math.round(rect.top * dpr),
          }
        : null;
    const key = JSON.stringify([id, bounds]);
    if (key === layoutKey) return;
    layoutKey = key;
    layoutQueue = layoutQueue
      .then(async () => {
        if (key === layoutKey) await browserCall("layout", { tabId: id, bounds });
      })
      .catch((error: unknown) => {
        if (id && key === layoutKey) fail(id, error);
      });
  });
}

let resize: ResizeObserver | null = null;

function init(): void {
  if (started) return;
  started = true;
  resize = new ResizeObserver(scheduleLayout);
  window.addEventListener("resize", scheduleLayout);
  document.getElementById("right-sidebar")?.addEventListener("animationend", scheduleLayout);
  window.visualViewport?.addEventListener("resize", scheduleLayout);
  const overlays = new MutationObserver(scheduleLayout);
  overlays.observe(document.body, {
    childList: true,
    subtree: true,
    attributes: true,
    attributeFilter: ["hidden"],
  });
  overlays.observe(document.documentElement, { attributes: true, attributeFilter: ["data-view"] });
  window.setInterval(() => void poll(), 450);
  let session = appState.getActiveSessionId();
  appState.subscribe(({ activeSessionId }) => {
    if (activeSessionId === session) return;
    session = activeSessionId;
    draftRevision++;
    if (current && browserTab(current).inspect) void browserAction(current, "cancel_inspect");
  });
  rightSidebarState.subscribe(() => {
    const open = new Set(
      rightSidebarState
        .getTabs()
        .filter(({ kind }) => kind === "browser")
        .map(({ id }) => id),
    );
    for (const id of tabs.keys()) {
      if (!open.has(id)) {
        tabs.delete(id);
        void browserCall("close", { tabId: id }).catch(console.warn);
      }
    }
  });
  getRpc().onNotification<{ tabId: string; url: string }>("browser.popup", ({ tabId, url }) => {
    if (current !== tabId) return;
    const tab = rightSidebarState.openTab({ kind: "browser", forceNew: true });
    void navigateBrowser(tab.id, url);
  });
  getRpc().onNotification<{ url: string }>("browser.popup_open_tab", ({ url }) => {
    openBrowser(url);
  });
  getRpc().onNotification<{ tabId: string; url: string }>(
    "browser.agent_open_tab",
    ({ tabId, url }) => {
      const existing = rightSidebarState.getTabs().find((t) => t.id === tabId);
      if (existing) {
        rightSidebarState.selectTab(existing.id);
      } else {
        rightSidebarState.openTab({ id: tabId, kind: "browser", forceNew: true });
      }
      browserTab(tabId).page = {
        url,
        title: "",
        back: false,
        forward: false,
        loading: true,
      };
      appState.setRightSidebarOpen(true);
      layoutKey = "";
      scheduleLayout();
      publish();
    },
  );
  getRpc().onNotification<{ tabId: string }>("browser.agent_focus_tab", ({ tabId }) => {
    const existing = rightSidebarState.getTabs().find((t) => t.id === tabId);
    if (existing) {
      rightSidebarState.selectTab(existing.id);
      appState.setRightSidebarOpen(true);
    }
  });
  getRpc().onNotification<{ tabId: string }>("browser.agent_close_tab", ({ tabId }) => {
    tabs.delete(tabId);
    rightSidebarState.closeTab(tabId);
  });
  getRpc().onNotification("browser.downloads", () => {
    document.dispatchEvent(new Event("operon-browser-downloads"));
  });
  initRemoteBrowserHostPublisher((tabId) => ({
    url: browserTab(tabId).page?.url ?? "",
    title: browserTab(tabId).page?.title ?? "",
  }));
}

/** Registers Desktop browser notification listeners at startup so agent-opened tabs open the right sidebar even before a manual Browser tab exists. */
export function initBrowserNotifications(): void {
  init();
}

export function openBrowser(input?: string): void {
  init();
  const tab = rightSidebarState.openTab({ kind: "browser", forceNew: true });
  appState.setRightSidebarOpen(true);
  const homeUrl = appState.getBrowserPreferences().home_url?.trim() || "https://www.google.com/";
  void navigateBrowser(tab.id, input?.trim() || homeUrl);
}

export function renderBrowser(container: HTMLElement, id: string): void {
  init();
  const entering = current !== id;
  if (entering && current) suspendBrowser();
  current = id;
  if (isRemoteDesktopBrowser()) {
    renderRemoteBrowserPreview(container, id, browserTab(id).page?.url);
    publish();
    return;
  }
  if (!viewport || viewport.parentElement !== container) {
    resize?.disconnect();
    viewport = document.createElement("div");
    viewport.className = "browser-viewport";
    message = document.createElement("div");
    message.className = "browser-viewport-message";
    message.setAttribute("role", "status");
    viewport.append(message);
    container.replaceChildren(viewport);
    resize?.observe(viewport);
  }
  publish();
  scheduleLayout();
  if (entering && !browserTab(id).page)
    document.querySelector<HTMLInputElement>(".browser-address input")?.focus();
}

export function suspendBrowser(): void {
  if (!current) return;
  const id = current;
  current = null;
  if (isRemoteDesktopBrowser()) {
    suspendRemoteBrowserPreview();
    return;
  }
  document.dispatchEvent(new Event("operon-browser-suspend"));
  if (tabs.get(id)?.inspect) void browserAction(id, "cancel_inspect");
  scheduleLayout();
}

export async function navigateBrowser(id: string, input: string): Promise<void> {
  const tab = browserTab(id);
  try {
    const url = resolveBrowserAddress(input, appState.getBrowserPreferences());
    if (!url) return;
    const revision = ++tab.revision;
    tab.error = "";
    tab.pickerRequest++;
    tab.inspect = false;
    const page = await browserCall<BrowserPage>("navigate", { tabId: id, url });
    if (tabs.get(id) !== tab || revision !== tab.revision) {
      if (!tabs.has(id)) void browserCall("close", { tabId: id }).catch(console.warn);
      return;
    }
    tab.page = page;
    layoutKey = "";
    scheduleLayout();
    publish();
  } catch (error) {
    fail(id, error);
  }
}

/** Re-encode large native viewport captures so they use the normal image send path. */
async function fitScreenshot(result: {
  data: string;
  size: number;
}): Promise<{ data: string; size: number }> {
  const maxBytes = 4 * 1024 * 1024;
  if (result.size <= maxBytes) return result;
  const raw = Uint8Array.from(atob(result.data), (byte) => byte.charCodeAt(0));
  const image = await createImageBitmap(new Blob([raw], { type: "image/png" }));
  try {
    const canvas = document.createElement("canvas");
    const ctx = canvas.getContext("2d");
    if (!ctx) throw new Error("The screenshot could not be resized.");
    let factor = Math.min(0.75, Math.sqrt(maxBytes / result.size));
    for (let attempt = 0; attempt < 4; attempt++, factor *= 0.65) {
      canvas.width = Math.max(1, Math.floor(image.width * factor));
      canvas.height = Math.max(1, Math.floor(image.height * factor));
      ctx.drawImage(image, 0, 0, canvas.width, canvas.height);
      const data = canvas.toDataURL("image/png").split(",")[1] ?? "";
      const size = (data.length / 4) * 3 - (data.match(/=*$/)?.[0].length ?? 0);
      if (size > 0 && size <= maxBytes) return { data, size };
    }
    throw new Error("The screenshot exceeds the conversation attachment limit.");
  } finally {
    image.close();
  }
}

export async function browserAction(id: string, action: string): Promise<void> {
  const tab = browserTab(id);
  tab.error = "";
  const revision = tab.revision;
  const draft = draftRevision;
  const matches = () =>
    current === id && tabs.get(id) === tab && tab.revision === revision && draftRevision === draft;
  let picker: number | undefined;
  try {
    if (action === "inspect") {
      if (tab.inspect) {
        await browserAction(id, "cancel_inspect");
        return;
      }
      picker = ++tab.pickerRequest;
      tab.inspect = true;
      publish();
      const result = await browserCall<{ url: string; label: string } | null>("inspect", {
        tabId: id,
      });
      if (picker !== tab.pickerRequest) return;
      if (
        result &&
        matches() &&
        !appendBrowserComment(`Page: ${result.url}\nSelected element: ${result.label}\nComment: `)
      ) {
        fail(id, "This conversation does not accept comments.");
      }
      tab.inspect = false;
    } else if (action === "screenshot") {
      const result = await browserCall<{ data: string; size: number; url: string }>("screenshot", {
        tabId: id,
      });
      if (!matches() || result.url !== tab.page?.url) return;
      const { data, size } = await fitScreenshot(result);
      if (matches() && !appendBrowserScreenshot(data, size)) {
        fail(id, "The screenshot could not be added to this draft.");
      }
    } else {
      if (action === "cancel_inspect") {
        tab.pickerRequest++;
        tab.inspect = false;
      }
      await browserCall(action, { tabId: id });
      if (action === "reload" && tab.page) {
        tab.page.error = undefined;
        layoutKey = "";
        scheduleLayout();
      }
      void poll();
    }
  } catch (error) {
    if (action === "inspect") {
      if (picker !== tab.pickerRequest) return;
      tab.inspect = false;
    }
    fail(id, error);
  }
  publish();
}
