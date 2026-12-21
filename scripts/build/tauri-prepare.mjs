/**
 * Pre-build/pre-dev hook invoked by Tauri (`beforeDevCommand` / `beforeBuildCommand`).
 *
 * Resolving paths from this script's location instead of `process.cwd()` ensures
 * `cargo tauri dev` and `cargo tauri build` succeed whether invoked from
 * `apps/tauri/`, `apps/tauri/src-tauri/`, or the repository root.
 */

import { execFileSync } from "node:child_process";
import { cpSync, rmSync } from "node:fs";
import { dirname, resolve } from "node:path";
import { fileURLToPath } from "node:url";
import { loadRepoEnv } from "../lib/env.mjs";

const __dirname = dirname(fileURLToPath(import.meta.url));
const repoRoot = resolve(__dirname, "..", "..");
loadRepoEnv(repoRoot);
const uiDir = resolve(repoRoot, "apps", "ui");
const isWin = process.platform === "win32";
const npmCmd = isWin ? "npm.cmd" : "npm";

function run(cmd, args, cwd) {
  if (isWin && cmd.endsWith(".cmd")) {
    execFileSync("cmd.exe", ["/d", "/s", "/c", cmd, ...args], {
      cwd,
      stdio: "inherit",
    });
    return;
  }
  execFileSync(cmd, args, { cwd, stdio: "inherit" });
}

// 1. Always compile the shared static UI into `apps/ui/dist/` and stage it into `apps/tauri/src/`.
run(npmCmd, ["run", "build"], uiDir);
const tauriSrc = resolve(repoRoot, "apps", "tauri", "src");
rmSync(tauriSrc, { recursive: true, force: true });
cpSync(resolve(uiDir, "dist"), tauriSrc, { recursive: true });

// 2. For Desktop builds (unless `--ui-only` is passed during `cargo tauri dev` to
//    avoid Cargo lock contention), also build the `operon` stdio daemon so it
//    sits right next to `operon-desktop` in `target/{debug,release}/`.
const uiOnly = process.argv.includes("--ui-only");
const targetPlatform = (process.env.TAURI_ENV_PLATFORM ?? "").toLowerCase();
const isMobile = targetPlatform === "android" || targetPlatform === "ios";

if (!uiOnly && !isMobile) {
  const cargoArgs = ["build", "-p", "operon-bridge"];
  if (process.env.TAURI_ENV_DEBUG === "false") {
    cargoArgs.push("--release");
  }
  run("cargo", cargoArgs, repoRoot);
}
