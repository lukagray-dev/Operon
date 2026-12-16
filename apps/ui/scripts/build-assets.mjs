/**
 * Build helper for the shared static UI (`apps/ui/`).
 *
 * Copies `src/index.html`, `src/css/`, `src/assets/`, and browser-ready
 * vendor bundles (`marked`, `dompurify`, `github-markdown-css`) into `dist/`
 * so `apps/ui/dist/` is a self-contained static bundle consumed by Tauri,
 * VS Code, and Chrome without Vite/Webpack dev servers.
 */

import { cpSync, existsSync, mkdirSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { dirname, resolve } from "node:path";
import { fileURLToPath } from "node:url";

const __dirname = dirname(fileURLToPath(import.meta.url));
const uiRoot = resolve(__dirname, "..");
const srcDir = resolve(uiRoot, "src");
const distDir = resolve(uiRoot, "dist");
const testDistDir = resolve(uiRoot, ".test-dist");
const nodeModulesDir = resolve(uiRoot, "node_modules");

const isCleanOnly = process.argv.includes("--clean");
const isTestAssetsOnly = process.argv.includes("--test");

if (isCleanOnly) {
  rmSync(distDir, { recursive: true, force: true });
  rmSync(testDistDir, { recursive: true, force: true });
  process.exit(0);
}

/**
 * Generates an ES module (`quoteData.js`) from `quote.json` so strict CSP WebViews
 * (such as VS Code without `connect-src` and mobile WKWebView/WebView2) can import
 * the quotes database directly via `script-src` without `fetch()` or JSON import assertions.
 */
function syncEmptyStateQuoteModule(targetJsRoot) {
  const srcJsonPath = resolve(srcDir, "ts", "main-content", "empty-state", "quote.json");
  if (!existsSync(srcJsonPath)) {
    return;
  }

  const rawJson = readFileSync(srcJsonPath, "utf8");
  const parsed = JSON.parse(rawJson);
  const targetDir = resolve(targetJsRoot, "main-content", "empty-state");
  mkdirSync(targetDir, { recursive: true });

  writeFileSync(resolve(targetDir, "quote.json"), rawJson, "utf8");
  writeFileSync(
    resolve(targetDir, "quoteData.js"),
    `// Auto-generated from quote.json by scripts/build-assets.mjs\nexport default ${JSON.stringify(parsed, null, 2)};\n`,
    "utf8",
  );
}

/**
 * Generates an ES module (`readmeData.js`) from the repository root `README.md`
 * so strict-CSP surfaces (VS Code, Chrome, Mobile) can preview the repo README
 * inside Settings -> About without external network requests.
 */
function syncRepoReadmeModule(targetJsRoot) {
  const repoReadmePath = resolve(uiRoot, "..", "..", "README.md");
  const rawReadme = existsSync(repoReadmePath) ? readFileSync(repoReadmePath, "utf8") : "";
  const targetDir = resolve(targetJsRoot, "settings", "main-content", "about");
  mkdirSync(targetDir, { recursive: true });

  writeFileSync(
    resolve(targetDir, "readmeData.js"),
    `// Auto-generated from repository README.md by scripts/build-assets.mjs\nexport default ${JSON.stringify(rawReadme)};\n`,
    "utf8",
  );
}

/**
 * Copies single-file ESM vendor modules (`marked.esm.js` and `purify.es.mjs`)
 * into the compiled JS output directory so both browsers (strict CSP) and Node
 * tests resolve relative `./vendor/...` imports identically without a bundler.
 */
function syncMarkdownVendorModules(targetJsRoot) {
  const targetVendorDir = resolve(targetJsRoot, "main-content", "messages", "markdown", "vendor");
  mkdirSync(targetVendorDir, { recursive: true });

  const markedEsm = resolve(nodeModulesDir, "marked", "lib", "marked.esm.js");
  if (existsSync(markedEsm)) {
    cpSync(markedEsm, resolve(targetVendorDir, "marked.esm.js"));
  }

  const purifyEsm = resolve(nodeModulesDir, "dompurify", "dist", "purify.es.mjs");
  if (existsSync(purifyEsm)) {
    cpSync(purifyEsm, resolve(targetVendorDir, "purify.es.mjs"));
  }
}

/**
 * Copies third-party CSS assets (`github-markdown-dark.css`) into `dist/assets/vendor/markdown/`.
 */
function syncVendorCssAssets(targetAssetsRoot) {
  const githubDarkCss = resolve(nodeModulesDir, "github-markdown-css", "github-markdown-dark.css");
  if (existsSync(githubDarkCss)) {
    const targetDir = resolve(targetAssetsRoot, "vendor", "markdown");
    mkdirSync(targetDir, { recursive: true });
    cpSync(githubDarkCss, resolve(targetDir, "github-markdown-dark.css"));
  }
}

if (isTestAssetsOnly) {
  const testTsRoot = resolve(testDistDir, "src", "ts");
  syncEmptyStateQuoteModule(testTsRoot);
  syncRepoReadmeModule(testTsRoot);
  syncMarkdownVendorModules(testTsRoot);
  process.exit(0);
}

mkdirSync(distDir, { recursive: true });

// Copy static HTML shell
for (const page of ["index.html", "browser-panel.html"]) {
  cpSync(resolve(srcDir, page), resolve(distDir, page));
}

// Copy CSS tokens & stylesheets
if (existsSync(resolve(srcDir, "css"))) {
  cpSync(resolve(srcDir, "css"), resolve(distDir, "css"), { recursive: true });
}

// Copy UI-specific SVG/image assets & vendor bundles (highlight, katex, xterm)
if (existsSync(resolve(srcDir, "assets"))) {
  cpSync(resolve(srcDir, "assets"), resolve(distDir, "assets"), { recursive: true });
}
syncVendorCssAssets(resolve(distDir, "assets"));

// Sync JSON/Markdown-backed runtime data & zero-bundler ESM vendor modules into `dist/js/`
syncEmptyStateQuoteModule(resolve(distDir, "js"));
syncRepoReadmeModule(resolve(distDir, "js"));
syncMarkdownVendorModules(resolve(distDir, "js"));

console.log("[operon-ui] Assembled static bundle in apps/ui/dist/");
