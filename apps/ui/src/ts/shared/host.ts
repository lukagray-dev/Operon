/**
 * Capability-driven runtime host detection.
 *
 * Inspects globals injected by each shell (Tauri, VS Code Webview, Chrome MV3)
 * and sets `<html data-host="...">` so CSS and features adapt without separate builds.
 */

import type { AppViewKind, HostKind, SettingsTabId } from "./types.js";

/** Subset of globals inspected to detect which shell loaded `apps/ui/dist/`. */
export interface HostEnvironment {
  search?: string;
  userAgent?: string;
  hasTauri?: boolean;
  hasVsCodeApi?: boolean;
  hasChromeRuntime?: boolean;
  dataView?: string;
  dataSettingsTab?: string;
  dataWorkspaceDir?: string;
}

const VALID_HOSTS: ReadonlySet<string> = new Set(["mobile", "desktop", "vscode", "chrome"]);

const VALID_SETTINGS_TABS: ReadonlySet<string> = new Set([
  "general",
  "appearance",
  "models",
  "permissions",
  "connectors",
  "schedule",
  "memory",
  "about",
]);

/**
 * Resolves the active `HostKind` deterministically from runtime globals.
 * Supports an explicit `?host=...` query override for testing/previews.
 */
export function detectHost(env: HostEnvironment): HostKind {
  if (env.search) {
    const queryHost = new URLSearchParams(env.search).get("host");
    if (queryHost && VALID_HOSTS.has(queryHost)) {
      return queryHost as HostKind;
    }
  }

  if (env.hasVsCodeApi) {
    return "vscode";
  }

  if (env.hasChromeRuntime) {
    return "chrome";
  }

  if (env.hasTauri) {
    const ua = (env.userAgent ?? "").toLowerCase();
    const isMobileUa = ua.includes("android") || ua.includes("iphone") || ua.includes("ipad");
    return isMobileUa ? "mobile" : "desktop";
  }

  return "desktop";
}

/**
 * Detects whether the shared `index.html` bundle booted as the main chat workspace
 * (`workspace`) or as a standalone editor/browser Settings tab (`settings`).
 */
export function detectViewKind(env: HostEnvironment): AppViewKind {
  if (env.search) {
    const queryView = new URLSearchParams(env.search).get("view");
    if (queryView === "settings") {
      return "settings";
    }
  }
  if (env.dataView === "settings") {
    return "settings";
  }
  return "workspace";
}

/**
 * Resolves an optional initial Settings tab requested via `?tab=...` or `data-settings-tab`.
 */
export function detectInitialSettingsTab(env: HostEnvironment): SettingsTabId | null {
  const normalizeTab = (raw: string | undefined): SettingsTabId | null => {
    if (!raw) return null;
    if (raw === "channels") return "connectors";
    return VALID_SETTINGS_TABS.has(raw) ? (raw as SettingsTabId) : null;
  };

  if (env.search) {
    const queryTab = new URLSearchParams(env.search).get("tab") ?? undefined;
    const mapped = normalizeTab(queryTab);
    if (mapped) {
      return mapped;
    }
  }
  return normalizeTab(env.dataSettingsTab);
}

/**
 * Resolves the host-supplied project workspace folder (injected by VS Code on `<html>`
 * via `data-workspace-dir`, or via `?workspace_dir=` for browser `?mock=1` previews).
 */
export function detectHostWorkspaceDir(env: HostEnvironment): string | null {
  if (env.search) {
    const queryWs = new URLSearchParams(env.search).get("workspace_dir");
    if (queryWs && queryWs.trim()) {
      return queryWs.trim();
    }
  }
  const attrWs = env.dataWorkspaceDir?.trim();
  return attrWs ? attrWs : null;
}

/** Reads the live browser globals into a plain `HostEnvironment` descriptor. */
export function readBrowserEnvironment(): HostEnvironment {
  const win = globalThis as Record<string, unknown>;
  const chromeObj = win.chrome as { runtime?: { id?: string } } | undefined;
  const docEl = typeof document !== "undefined" ? document.documentElement : null;

  return {
    search: typeof location !== "undefined" ? location.search : "",
    userAgent: typeof navigator !== "undefined" ? navigator.userAgent : "",
    hasTauri: typeof win.__TAURI_INTERNALS__ !== "undefined",
    hasVsCodeApi: typeof win.acquireVsCodeApi === "function",
    hasChromeRuntime: Boolean(chromeObj?.runtime?.id),
    dataView: docEl?.dataset.view,
    dataSettingsTab: docEl?.dataset.settingsTab,
    dataWorkspaceDir: docEl?.dataset.workspaceDir,
  };
}

/** Applies `<html data-host="...">` on the active document. */
export function applyHostAttribute(host: HostKind): void {
  if (typeof document !== "undefined") {
    document.documentElement.dataset.host = host;
  }
}

/** Applies `<html data-view="...">` on the active document (`workspace` or `settings`). */
export function applyViewAttribute(view: AppViewKind): void {
  if (typeof document !== "undefined") {
    document.documentElement.dataset.view = view;
  }
}

/**
 * Resolves a relative `./assets/...` path to a host-safe URL.
 *
 * In VS Code Webviews, dynamically constructed `<img>` elements cannot use
 * document-relative `./assets/...` because the document origin is `vscode-webview://`.
 * `webviewHtml.ts` injects `<html data-asset-base="...">` pointing to `asWebviewUri(uiRoot/assets)`.
 */
export function resolveAssetUrl(relativePath: string): string {
  const clean = relativePath.replace(/^\.\//, "");
  if (typeof document !== "undefined") {
    const assetBase = document.documentElement?.dataset.assetBase?.trim();
    if (assetBase && clean.startsWith("assets/")) {
      return `${assetBase.replace(/\/+$/, "")}/${clean.slice("assets/".length)}`;
    }
  }
  return `./${clean}`;
}
