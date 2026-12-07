/**
 * Build helper for the shared static UI (`apps/ui/`).
 *
 * Copies `src/index.html`, `src/css/`, and `src/assets/` into `dist/` so
 * `apps/ui/dist/` is a self-contained static bundle consumed by Tauri, VS Code,
 * and Chrome without any Vite/Webpack dev servers.
 */

import { cpSync, existsSync, mkdirSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { dirname, resolve } from "node:path";
import { fileURLToPath } from "node:url";

const __dirname = dirname(fileURLToPath(import.meta.url));
const uiRoot = resolve(__dirname, "..");
const srcDir = resolve(uiRoot, "src");
const distDir = resolve(uiRoot, "dist");
const testDistDir = resolve(uiRoot, ".test-dist");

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

if (isTestAssetsOnly) {
  syncEmptyStateQuoteModule(resolve(testDistDir, "src", "ts"));
  process.exit(0);
}

mkdirSync(distDir, { recursive: true });

// Copy static HTML shell
cpSync(resolve(srcDir, "index.html"), resolve(distDir, "index.html"));

// Copy CSS tokens & stylesheets
if (existsSync(resolve(srcDir, "css"))) {
  cpSync(resolve(srcDir, "css"), resolve(distDir, "css"), { recursive: true });
}

// Copy UI-specific SVG/image assets
if (existsSync(resolve(srcDir, "assets"))) {
  cpSync(resolve(srcDir, "assets"), resolve(distDir, "assets"), { recursive: true });
}

// Sync JSON-backed runtime data modules into `dist/js/`
syncEmptyStateQuoteModule(resolve(distDir, "js"));

console.log("[operon-ui] Assembled static bundle in apps/ui/dist/");
