/** Web links use the browser supplied by the current application host. */
import { getRpc } from "./rpc.js";
import { appState } from "./state.js";

export async function openHostLink(href: string): Promise<{ ok: boolean }> {
  const url = new URL(href);
  const host = appState.getHostKind();
  if (url.protocol === "mailto:") return getRpc().call("shell.open_external", { url: url.href });
  if (!["http:", "https:"].includes(url.protocol) || url.username || url.password) {
    throw new Error("Expected an HTTP or HTTPS link without credentials.");
  }
  const openInExternal = appState.getBrowserPreferences().open_links_in === "external";
  if (host === "desktop") {
    if (openInExternal) return getRpc().call("shell.open_external", { url: url.href });
    // Import lazily because the Browser also depends on the composer and Markdown renderer.
    const { openBrowser } = await import("../right-sidebar/main-content/browser/browser.js");
    appState.setSettingsOpen(false);
    openBrowser(url.href);
    return { ok: true };
  }
  if (host === "vscode") {
    if (openInExternal) return getRpc().call("shell.open_external", { url: url.href });
    return getRpc().call("shell.open_browser", { url: url.href });
  }
  return getRpc().call("shell.open_external", { url: url.href });
}

export function openAppLink(href: string): void {
  void openHostLink(href).catch((error) => console.warn("Unable to open link:", error));
}
