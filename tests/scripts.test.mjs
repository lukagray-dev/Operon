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
import { loadRepoEnv, parseDotEnv } from "../scripts/lib/env.mjs";
import {
  ingestLitellmCatalog,
  ingestOpenRouterCatalog,
  sortCatalogKeys,
  syncModelCatalog,
} from "../scripts/tools/update-model-catalog.mjs";

const __dirname = dirname(fileURLToPath(import.meta.url));
const repoRoot = resolve(__dirname, "..");

test("parseDotEnv and loadRepoEnv handle comments, quotes, and preserve existing env vars", () => {
  const parsed = parseDotEnv(
    [
      "# comment",
      'OPERON_GOOGLE_CLIENT_ID="id-from-dotenv"',
      "export OPERON_GOOGLE_CLIENT_SECRET='sec-from-dotenv'",
      "EMPTY_KEY=",
    ].join("\n"),
  );
  assert.equal(parsed.OPERON_GOOGLE_CLIENT_ID, "id-from-dotenv");
  assert.equal(parsed.OPERON_GOOGLE_CLIENT_SECRET, "sec-from-dotenv");
  assert.equal(parsed.EMPTY_KEY, "");

  const tmpRoot = resolve(repoRoot, ".temp", "dotenv-test");
  mkdirSync(tmpRoot, { recursive: true });
  writeFileSync(
    resolve(tmpRoot, ".env"),
    "OPERON_DOTENV_TEST_A=from-file\nOPERON_DOTENV_TEST_B=from-file-b\n",
    "utf8",
  );
  process.env.OPERON_DOTENV_TEST_A = "from-ci-secret";
  delete process.env.OPERON_DOTENV_TEST_B;
  try {
    loadRepoEnv(tmpRoot);
    assert.equal(process.env.OPERON_DOTENV_TEST_A, "from-ci-secret");
    assert.equal(process.env.OPERON_DOTENV_TEST_B, "from-file-b");
  } finally {
    delete process.env.OPERON_DOTENV_TEST_A;
    delete process.env.OPERON_DOTENV_TEST_B;
    rmSync(tmpRoot, { recursive: true, force: true });
  }
});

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

test("update-model-catalog merges LiteLLM + OpenRouter specs, aliases, and vision/video flags", () => {
  const map = {};

  ingestLitellmCatalog(
    {
      sample_spec: { max_input_tokens: 999999 },
      "anthropic/claude-sonnet-4-5": {
        max_input_tokens: 200000,
        max_output_tokens: 64000,
        supports_vision: true,
      },
      "invalid-zero-ctx": { max_input_tokens: 0 },
    },
    map,
  );

  assert.equal(map["anthropic/claude-sonnet-4-5"].context_window, 200000);
  assert.equal(map["anthropic/claude-sonnet-4-5"].supports_vision, true);
  assert.equal(map["claude-sonnet-4-5"].max_output_tokens, 64000);
  assert.equal(map["sample_spec"], undefined);
  assert.equal(map["invalid-zero-ctx"], undefined);

  ingestOpenRouterCatalog(
    {
      data: [
        {
          id: "google/gemini-2.5-pro",
          context_length: 1048576,
          top_provider: { max_completion_tokens: 65536 },
          architecture: { input_modalities: ["text", "image", "video"] },
        },
        {
          // Should not overwrite existing short alias `claude-sonnet-4-5` from LiteLLM
          id: "mirror/claude-sonnet-4-5",
          context_length: 100000,
        },
      ],
    },
    map,
  );

  assert.equal(map["google/gemini-2.5-pro"].context_window, 1048576);
  assert.equal(map["gemini-2.5-pro"].supports_vision, true);
  assert.equal(map["gemini-2.5-pro"].supports_video, true);
  assert.equal(map["claude-sonnet-4-5"].context_window, 200000);

  const sorted = sortCatalogKeys(map);
  const keys = Object.keys(sorted);
  assert.deepEqual(keys, [...keys].sort());
});

test("syncModelCatalog preserves existing models.json when all upstreams fail", async () => {
  const probeDir = resolve(repoRoot, ".temp", "catalog-sync-test");
  const targetFile = resolve(probeDir, "models.json");
  rmSync(probeDir, { recursive: true, force: true });
  mkdirSync(probeDir, { recursive: true });
  writeFileSync(targetFile, '{"preserved":true}\n', "utf8");

  try {
    await assert.rejects(
      () =>
        syncModelCatalog({
          targetFile,
          fetchFn: async () => null,
        }),
      /zero models/i,
    );
    assert.equal(readFileSync(targetFile, "utf8"), '{"preserved":true}\n');
  } finally {
    rmSync(probeDir, { recursive: true, force: true });
  }
});
