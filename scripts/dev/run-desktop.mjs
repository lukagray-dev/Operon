/**
 * Builds and runs the Operon Desktop app (`apps/tauri`) via `cargo tauri dev`.
 *
 * Runs `tauri-prepare.mjs` synchronously first so `apps/ui/dist/` and `operon.exe`
 * exist before `cargo tauri dev` starts (avoiding Tauri's async `beforeDevCommand`
 * race against `tauri::generate_context!()`).
 *
 * Usage:
 *   node scripts/dev/run-desktop.mjs [--release]
 */

import { execFileSync } from "node:child_process";
import { dirname, resolve } from "node:path";
import { fileURLToPath } from "node:url";
import { loadRepoEnv } from "../lib/env.mjs";

const __dirname = dirname(fileURLToPath(import.meta.url));
const repoRoot = resolve(__dirname, "..", "..");
loadRepoEnv(repoRoot);
const tauriDir = resolve(repoRoot, "apps", "tauri");
const isRelease = process.argv.includes("--release");

// 1. Synchronously prepare `apps/ui/dist/` and the `operon` daemon binary first.
execFileSync(
  process.execPath,
  [resolve(__dirname, "..", "build", "tauri-prepare.mjs")],
  {
    cwd: repoRoot,
    env: {
      ...process.env,
      TAURI_ENV_DEBUG: isRelease ? "false" : "true",
    },
    stdio: "inherit",
  },
);

// 2. Launch Tauri desktop shell.
const args = ["tauri", "dev", "--no-dev-server"];
if (isRelease) {
  args.push("--release");
}

console.log(`[run-desktop] Launching Operon Desktop from ${tauriDir}...`);
execFileSync("cargo", args, {
  cwd: tauriDir,
  stdio: "inherit",
});
