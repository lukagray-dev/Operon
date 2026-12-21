/** Web links use the browser supplied by the effective application host. */
import { getRpc } from "./rpc.js";
import { appState } from "./state.js";

export interface OpenHostLinkOptions {
  /** Force opening on the local device (e.g. Settings/About/OAuth links on Mobile). */
  localOnly?: boolean;
}

export async function openHostLink(
  href: string,
  options: OpenHostLinkOptions = {},
): Promise<{ ok: boolean }> {
  const url = new URL(href);
  const localOnly = options.localOnly === true;
  if (url.protocol === "mailto:") {
    return getRpc().call("shell.open_external", {
      url: url.href,
      ...(localOnly ? { local_only: true } : {}),
    });
  }
  if (!["http:", "https:"].includes(url.protocol) || url.username || url.password) {
    throw new Error("Expected an HTTP or HTTPS link without credentials.");
  }
  if (localOnly) {
    return getRpc().call("shell.open_external", { url: url.href, local_only: true });
  }
  const effectiveHost = appState.getEffectiveHostKind();
  const openInExternal = appState.getBrowserPreferences().open_links_in === "external";
  if (effectiveHost === "desktop") {
    if (openInExternal) return getRpc().call("shell.open_external", { url: url.href });
    // Import lazily because the Browser also depends on the composer and Markdown renderer.
    const { openBrowser } = await import("../right-sidebar/main-content/browser/browser.js");
    appState.setSettingsOpen(false);
    openBrowser(url.href);
    return { ok: true };
  }
  if (effectiveHost === "vscode") {
    if (openInExternal) return getRpc().call("shell.open_external", { url: url.href });
    return getRpc().call("shell.open_browser", { url: url.href });
  }
  return getRpc().call("shell.open_external", { url: url.href });
}

export function openAppLink(href: string, options?: OpenHostLinkOptions): void {
  void openHostLink(href, options).catch((error) => console.warn("Unable to open link:", error));
}
