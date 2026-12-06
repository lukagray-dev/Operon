/**
 * Build helper for the shared static UI (`apps/ui/`).
 *
 * Copies `src/index.html`, `src/css/`, and `src/assets/` into `dist/` so
 * `apps/ui/dist/` is a self-contained static bundle consumed by Tauri, VS Code,
 * and Chrome without any Vite/Webpack dev servers.
 */

import { cpSync, existsSync, mkdirSync, rmSync } from "node:fs";
import { dirname, resolve } from "node:path";
import { fileURLToPath } from "node:url";

const __dirname = dirname(fileURLToPath(import.meta.url));
const uiRoot = resolve(__dirname, "..");
const srcDir = resolve(uiRoot, "src");
const distDir = resolve(uiRoot, "dist");

const isCleanOnly = process.argv.includes("--clean");

if (isCleanOnly) {
  rmSync(distDir, { recursive: true, force: true });
  rmSync(resolve(uiRoot, ".test-dist"), { recursive: true, force: true });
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

console.log("[operon-ui] Assembled static bundle in apps/ui/dist/");
