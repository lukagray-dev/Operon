/**
 * Cross-surface monorepo build & asset distribution script.
 *
 * Orchestrates the exact build order defined in `docs/FOLDER-STRUCTURE.md`:
 * 1. Compile `apps/ui/` (`apps/ui/src/` -> `apps/ui/dist/`)
 * 2. Build `operon` daemon binary (`cargo build -p operon-bridge`)
 * 3. Build `apps/vscode/` TypeScript extension host (`out/`)
 * 4. Copy `apps/ui/dist/` and the `operon` binary into `apps/vscode/{ui,bin}` and
 *    `apps/chrome/{ui,bin}` (all gitignored build staging folders).
 */

import { execFileSync } from "node:child_process";
import { createHash } from "node:crypto";
import { cpSync, createReadStream, existsSync, mkdirSync, rmSync } from "node:fs";
import { dirname, resolve } from "node:path";
import { fileURLToPath } from "node:url";
import { loadRepoEnv } from "../lib/env.mjs";

const __dirname = dirname(fileURLToPath(import.meta.url));
const repoRoot = resolve(__dirname, "..", "..");
loadRepoEnv(repoRoot);
const isRelease = process.argv.includes("--release");
const profile = isRelease ? "release" : "debug";
const isWin = process.platform === "win32";
const npmCmd = isWin ? "npm.cmd" : "npm";
const binName = isWin ? "operon.exe" : "operon";

function run(cmd, args, cwd) {
  console.log(`\n[build-all] > ${cmd} ${args.join(" ")} (in ${cwd})`);
  if (isWin && cmd.endsWith(".cmd")) {
    execFileSync("cmd.exe", ["/d", "/s", "/c", cmd, ...args], {
      cwd,
      stdio: "inherit",
    });
    return;
  }
  execFileSync(cmd, args, {
    cwd,
    stdio: "inherit",
  });
}

async function fileDigest(path) {
  const hash = createHash("sha256");
  for await (const chunk of createReadStream(path)) hash.update(chunk);
  return hash.digest("hex");
}

// 1. Install dependencies if node_modules are missing, then compile shared UI.
const uiDir = resolve(repoRoot, "apps", "ui");
if (!existsSync(resolve(uiDir, "node_modules"))) {
  run(npmCmd, ["install"], uiDir);
}
run(npmCmd, ["run", "build"], uiDir);

// 2. Build the headless Rust daemon binary (`operon`).
const skipCargo = process.argv.includes("--skip-cargo");
const compiledDaemon = resolve(repoRoot, "target", profile, binName);
if (!skipCargo || !existsSync(compiledDaemon)) {
  const cargoArgs = ["build", "-p", "operon-bridge"];
  if (isRelease) {
    cargoArgs.push("--release");
  }
  run("cargo", cargoArgs, repoRoot);
} else {
  console.log(`[build-all] Reusing existing ${compiledDaemon} (--skip-cargo)`);
}
if (!existsSync(compiledDaemon)) {
  throw new Error(`Expected compiled daemon binary at ${compiledDaemon}`);
}

// 3. Build VS Code extension host TypeScript.
const vscodeDir = resolve(repoRoot, "apps", "vscode");
if (!existsSync(resolve(vscodeDir, "node_modules"))) {
  run(npmCmd, ["install"], vscodeDir);
}
run(npmCmd, ["run", "build"], vscodeDir);

// 4. Stage `ui/` and `bin/` inside `apps/vscode` and `apps/chrome`,
//    and `src/` inside `apps/tauri`.
const uiDist = resolve(uiDir, "dist");
for (const appDir of [vscodeDir, resolve(repoRoot, "apps", "chrome")]) {
  const targetUi = resolve(appDir, "ui");
  const targetBinDir = resolve(appDir, "bin");
  rmSync(targetUi, { recursive: true, force: true });
  mkdirSync(targetBinDir, { recursive: true });
  cpSync(uiDist, targetUi, { recursive: true });
  const targetDaemon = resolve(targetBinDir, binName);
  try {
    cpSync(compiledDaemon, targetDaemon);
  } catch (err) {
    // Windows locks running executables. An identical daemon can stay in place.
    if (!isWin || !["EACCES", "EPERM", "EBUSY", "EIO"].includes(err.code) || !existsSync(targetDaemon)) {
      throw err;
    }
    const [compiledDigest, stagedDigest] = await Promise.all([
      fileDigest(compiledDaemon),
      fileDigest(targetDaemon),
    ]);
    if (compiledDigest !== stagedDigest) throw err;
    console.log(`[build-all] Reusing the already staged daemon at ${targetDaemon}`);
  }
}
const tauriSrc = resolve(repoRoot, "apps", "tauri", "src");
rmSync(tauriSrc, { recursive: true, force: true });
cpSync(uiDist, tauriSrc, { recursive: true });

console.log("\n[build-all] All surfaces staged successfully.");
