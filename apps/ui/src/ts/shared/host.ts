/**
 * Capability-driven runtime host detection.
 *
 * Inspects globals injected by each shell (Tauri, VS Code Webview, Chrome MV3)
 * and sets `<html data-host="...">` so CSS and features adapt without separate builds.
 */

import type { HostKind } from "./types.js";

/** Subset of globals inspected to detect which shell loaded `apps/ui/dist/`. */
export interface HostEnvironment {
  search?: string;
  userAgent?: string;
  hasTauri?: boolean;
  hasVsCodeApi?: boolean;
  hasChromeRuntime?: boolean;
}

const VALID_HOSTS: ReadonlySet<string> = new Set([
  "mobile",
  "desktop",
  "vscode",
  "chrome",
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
    const isMobileUa =
      ua.includes("android") || ua.includes("iphone") || ua.includes("ipad");
    return isMobileUa ? "mobile" : "desktop";
  }

  return "desktop";
}

/** Reads the live browser globals into a plain `HostEnvironment` descriptor. */
export function readBrowserEnvironment(): HostEnvironment {
  const win = globalThis as Record<string, unknown>;
  const chromeObj = win.chrome as
    | { runtime?: { id?: string } }
    | undefined;

  return {
    search: typeof location !== "undefined" ? location.search : "",
    userAgent: typeof navigator !== "undefined" ? navigator.userAgent : "",
    hasTauri: typeof win.__TAURI_INTERNALS__ !== "undefined",
    hasVsCodeApi: typeof win.acquireVsCodeApi === "function",
    hasChromeRuntime: Boolean(chromeObj?.runtime?.id),
  };
}

/** Applies `<html data-host="...">` on the active document. */
export function applyHostAttribute(host: HostKind): void {
  if (typeof document !== "undefined") {
    document.documentElement.dataset.host = host;
  }
}
