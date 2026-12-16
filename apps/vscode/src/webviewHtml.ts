/**
 * Pure HTML transformer that adapts the shared `ui/dist/index.html` bundle for
 * VS Code Webview security rules (`Content-Security-Policy` + `asWebviewUri`).
 */

/** Optional view configuration injected into the root `<html>` attributes. */
export interface RenderWebviewHtmlOptions {
  view?: "workspace" | "settings";
  initialTab?: string;
  workspaceDir?: string | null;
}

/** Escapes attribute characters so arbitrary workspace paths cannot break HTML markup. */
function escapeHtmlAttribute(raw: string): string {
  return raw
    .replace(/&/g, "&amp;")
    .replace(/"/g, "&quot;")
    .replace(/</g, "&lt;")
    .replace(/>/g, "&gt;");
}

/**
 * Rewrites relative `./` asset references in `rawHtml` using `resolveAssetUri`
 * and injects a strict CSP meta tag bound to `cspSource`.
 */
export function renderWebviewHtml(
  rawHtml: string,
  cspSource: string,
  resolveAssetUri: (relativePath: string) => string,
  options?: RenderWebviewHtmlOptions,
): string {
  const cspTag = `<meta http-equiv="Content-Security-Policy" content="default-src 'none'; media-src data:; img-src ${cspSource} data: https://*.googleusercontent.com; font-src ${cspSource}; style-src ${cspSource}; script-src ${cspSource};" />`;

  // Rewrite href="./..." and src="./..." to Webview-safe URIs while preserving HTML structure.
  let rewritten = rawHtml.replace(
    /\b(href|src)="\.\/([^"]+)"/g,
    (_match, attr: string, relPath: string) => `${attr}="${resolveAssetUri(relPath)}"`,
  );

  // Set explicit host + view + asset-base + workspace-dir attributes without inline scripts so strict CSP stays intact.
  const attrParts = ['data-host="vscode"'];
  if (options?.view) {
    attrParts.push(`data-view="${options.view}"`);
  }
  if (options?.initialTab && /^[a-z0-9-]+$/i.test(options.initialTab)) {
    attrParts.push(`data-settings-tab="${options.initialTab}"`);
  }
  const cleanWorkspaceDir = options?.workspaceDir?.trim();
  if (cleanWorkspaceDir) {
    attrParts.push(`data-workspace-dir="${escapeHtmlAttribute(cleanWorkspaceDir)}"`);
  }
  const assetBaseUri = resolveAssetUri("assets").replace(/\/+$/, "");
  attrParts.push(`data-asset-base="${assetBaseUri}"`);
  rewritten = rewritten.replace(/data-host="desktop"/, attrParts.join(" "));

  // Inject CSP right after <head>.
  return rewritten.replace("<head>", `<head>\n    ${cspTag}`);
}
