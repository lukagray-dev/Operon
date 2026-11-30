/**
 * Pure HTML transformer that adapts the shared `ui/dist/index.html` bundle for
 * VS Code Webview security rules (`Content-Security-Policy` + `asWebviewUri`).
 */

/**
 * Rewrites relative `./` asset references in `rawHtml` using `resolveAssetUri`
 * and injects a strict CSP meta tag bound to `cspSource`.
 */
export function renderWebviewHtml(
  rawHtml: string,
  cspSource: string,
  resolveAssetUri: (relativePath: string) => string,
): string {
  const cspTag = `<meta http-equiv="Content-Security-Policy" content="default-src 'none'; img-src ${cspSource} data:; font-src ${cspSource}; style-src ${cspSource}; script-src ${cspSource};" />`;

  // Rewrite href="./..." and src="./..." to Webview-safe URIs while preserving HTML structure.
  const rewritten = rawHtml.replace(
    /\b(href|src)="\.\/([^"]+)"/g,
    (_match, attr: string, relPath: string) => `${attr}="${resolveAssetUri(relPath)}"`,
  );

  // Inject CSP + VS Code host marker right after <head>.
  return rewritten.replace("<head>", `<head>\n    ${cspTag}`);
}
