/**
 * Unit tests for Operon runner script helpers (ADB parsing, NDK discovery,
 * Chrome unpacked extension ID calculation, and Tauri hook path resolution).
 */

import assert from "node:assert/strict";
import { execFileSync } from "node:child_process";
import { mkdirSync, readFileSync, rmSync, utimesSync, writeFileSync } from "node:fs";
import { dirname, resolve } from "node:path";
import test from "node:test";
import { fileURLToPath } from "node:url";
import {
  findLatestApk,
  parseAdbDevices,
  selectTargetDevice,
} from "../scripts/lib/android-adb.mjs";
import { computeChromeUnpackedId } from "../scripts/lib/chrome-id.mjs";

const __dirname = dirname(fileURLToPath(import.meta.url));
const repoRoot = resolve(__dirname, "..");

test("parseAdbDevices and selectTargetDevice prioritize physical USB-debugging phones", () => {
  const sample = [
    "List of devices attached",
    "emulator-5554          device product:sdk_gphone64_x86_64 model:sdk_gphone64_x86_64",
    "R5CT12345AB            device product:b0q model:SM_S908E transport_id:2",
    "ABC999                 unauthorized usb:1-2",
    "",
  ].join("\n");

  const parsed = parseAdbDevices(sample);
  assert.equal(parsed.length, 3);

  const selected = selectTargetDevice(parsed);
  assert.equal(selected.ready?.serial, "R5CT12345AB");
  assert.equal(selected.ready?.isEmulator, false);
  assert.equal(selected.unauthorized.length, 1);
  assert.equal(selected.unauthorized[0].serial, "ABC999");
});

test("computeChromeUnpackedId returns 32-char a-p Chromium extension ID", () => {
  const winId = computeChromeUnpackedId("D:\\Operon\\apps\\chrome", "win32");
  assert.match(winId, /^[a-p]{32}$/);

  const posixId = computeChromeUnpackedId("/Users/dev/Operon/apps/chrome", "darwin");
  assert.match(posixId, /^[a-p]{32}$/);
  assert.notEqual(winId, posixId);
});

test("tauri.conf.json beforeBuildCommand works from apps/tauri without shell quoting", () => {
  const tauriConf = JSON.parse(
    readFileSync(resolve(repoRoot, "apps", "tauri", "src-tauri", "tauri.conf.json"), "utf8"),
  );

  // Match tauri-cli's direct whitespace-split invocation (no shell quoting layer).
  const [cmd, ...args] = tauriConf.build.beforeBuildCommand.trim().split(/\s+/);
  execFileSync(cmd, args, {
    cwd: resolve(repoRoot, "apps", "tauri"),
    stdio: "pipe",
  });
});

test("findLatestApk strictly filters by debug vs release variant", () => {
  const probeRoot = resolve(repoRoot, ".temp", "apk-variant-test");
  const debugDir = resolve(probeRoot, "universal", "debug");
  const releaseDir = resolve(probeRoot, "universal", "release");
  rmSync(probeRoot, { recursive: true, force: true });
  mkdirSync(debugDir, { recursive: true });
  mkdirSync(releaseDir, { recursive: true });

  const debugApk = resolve(debugDir, "app-universal-debug.apk");
  const releaseApk = resolve(releaseDir, "app-universal-release-unsigned.apk");
  writeFileSync(debugApk, "dbg");
  writeFileSync(releaseApk, "rel");
  // Make release APK newer than debug APK to simulate prior --release build.
  const newer = new Date(Date.now() + 60_000);
  utimesSync(releaseApk, newer, newer);

  try {
    assert.equal(findLatestApk(probeRoot, "debug"), debugApk);
    assert.equal(findLatestApk(probeRoot, "release"), releaseApk);
  } finally {
    rmSync(probeRoot, { recursive: true, force: true });
  }
});
