/**
 * Builds the Operon Android mobile app first, then checks `adb` for a connected
 * USB-debugging phone. If one is connected, installs and launches the APK on it.
 *
 * Usage:
 *   node scripts/dev/run-mobile.mjs [--release]
 */

import { execFileSync } from "node:child_process";
import { existsSync, mkdirSync, rmSync, symlinkSync, writeFileSync } from "node:fs";
import { homedir } from "node:os";
import { dirname, resolve } from "node:path";
import { fileURLToPath } from "node:url";
import {
  findLatestApk,
  parseAdbDevices,
  resolveAdbBinary,
  resolveBuildTool,
  resolveNdkHome,
  selectTargetDevice,
} from "../lib/android-adb.mjs";
import { loadRepoEnv } from "../lib/env.mjs";

const __dirname = dirname(fileURLToPath(import.meta.url));
const repoRoot = resolve(__dirname, "..", "..");
loadRepoEnv(repoRoot);
const tauriDir = resolve(repoRoot, "apps", "tauri");
const androidGenDir = resolve(tauriDir, "src-tauri", "gen", "android");
const isRelease = process.argv.includes("--release");

const env = { ...process.env };
if (!String(env.JAVA_TOOL_OPTIONS ?? "").includes("preferIPv4Stack")) {
  env.JAVA_TOOL_OPTIONS = `${env.JAVA_TOOL_OPTIONS ?? ""} -Djava.net.preferIPv4Stack=true`.trim();
}
const ndkHome = resolveNdkHome(env);
if (ndkHome) {
  env.NDK_HOME = ndkHome;
  console.log(`[run-mobile] Using NDK_HOME=${ndkHome}`);
}

if (!env.ANDROID_HOME && !env.ANDROID_SDK_ROOT) {
  console.error(
    "[run-mobile] ANDROID_HOME is not set. Configure Android SDK before building mobile.",
  );
  process.exit(1);
}

// On Windows, `cargo tauri android` symlinks compiled `.so` files into `jniLibs/`.
// Fail fast in <1s with clear instructions instead of failing after a long Rust build.
if (process.platform === "win32") {
  const probeDir = resolve(repoRoot, ".temp", "symlink-probe");
  const probeSrc = resolve(probeDir, "src.txt");
  const probeDst = resolve(probeDir, "dst.txt");
  mkdirSync(probeDir, { recursive: true });
  writeFileSync(probeSrc, "probe", "utf8");
  rmSync(probeDst, { force: true });
  try {
    symlinkSync(probeSrc, probeDst);
  } catch (err) {
    if (err && typeof err === "object" && "code" in err && err.code === "EPERM") {
      console.error(
        [
          "[run-mobile] Windows blocked symlink creation required by `cargo tauri android`.",
          "Fix (one-time): Open Windows Settings -> System / Privacy & security -> For developers -> turn ON 'Developer Mode', then reopen your terminal.",
          "Alternative: Run your terminal as Administrator and re-run `scripts\\run-mobile.bat`.",
        ].join("\n"),
      );
      process.exit(1);
    }
    throw err;
  } finally {
    rmSync(probeDir, { recursive: true, force: true });
  }
}

// 1. Initialize Tauri Android Gradle scaffold on first run if missing.
if (!existsSync(androidGenDir)) {
  console.log("[run-mobile] Initializing Tauri Android project...");
  execFileSync("cargo", ["tauri", "android", "init", "--ci", "--skip-targets-install"], {
    cwd: tauriDir,
    env,
    stdio: "inherit",
  });
}

// 2. Always build the Android APK first.
const buildArgs = ["tauri", "android", "build", "--apk", "-t", "aarch64"];
if (!isRelease) {
  buildArgs.push("--debug");
}

console.log("[run-mobile] Building Android APK...");
execFileSync("cargo", buildArgs, {
  cwd: tauriDir,
  env,
  stdio: "inherit",
});

const variant = isRelease ? "release" : "debug";
const apkRoot = resolve(androidGenDir, "app", "build", "outputs", "apk");
const apkPath = findLatestApk(apkRoot, variant);
if (!apkPath) {
  console.error(`[run-mobile] Build completed, but no ${variant} .apk found under ${apkRoot}`);
  process.exit(1);
}
console.log(`[run-mobile] Built APK: ${apkPath}`);

// 3. Check ADB for a connected mobile phone with USB debugging enabled.
const adbBin = resolveAdbBinary(env);
let adbOutput = "";
try {
  adbOutput = execFileSync(adbBin, ["devices", "-l"], {
    env,
    encoding: "utf8",
  });
} catch (err) {
  console.warn(
    `[run-mobile] Could not query adb (${adbBin}): ${err instanceof Error ? err.message : String(err)}`,
  );
  process.exit(0);
}

const devices = parseAdbDevices(adbOutput);
const { ready, unauthorized } = selectTargetDevice(devices);

if (unauthorized.length > 0 && !ready) {
  console.warn(
    `[run-mobile] Found unauthorized device (${unauthorized[0].serial}). Accept the USB debugging prompt on your phone, then re-run.`,
  );
  process.exit(0);
}

if (!ready) {
  console.log(
    "[run-mobile] No USB-debugging mobile device connected. APK is built and ready to install.",
  );
  process.exit(0);
}

/**
 * Signs an `-unsigned.apk` with the local Android debug keystore so it can be
 * installed directly onto a USB-debugging phone via `adb install`.
 */
function ensureInstallableApk(rawApkPath) {
  if (!rawApkPath.endsWith("-unsigned.apk")) {
    return rawApkPath;
  }

  const zipalign = resolveBuildTool(env, "zipalign");
  const apksigner = resolveBuildTool(env, "apksigner");
  if (!zipalign || !apksigner) {
    console.error(
      "[run-mobile] Cannot sign release APK: missing zipalign/apksigner in $ANDROID_HOME/build-tools.",
    );
    process.exit(1);
  }

  const androidDotDir = resolve(homedir(), ".android");
  const debugKeystore = resolve(androidDotDir, "debug.keystore");
  if (!existsSync(debugKeystore)) {
    mkdirSync(androidDotDir, { recursive: true });
    const keytool = env.JAVA_HOME
      ? resolve(env.JAVA_HOME, "bin", process.platform === "win32" ? "keytool.exe" : "keytool")
      : "keytool";
    execFileSync(
      keytool,
      [
        "-genkeypair",
        "-v",
        "-keystore",
        debugKeystore,
        "-storepass",
        "android",
        "-alias",
        "androiddebugkey",
        "-keypass",
        "android",
        "-keyalg",
        "RSA",
        "-keysize",
        "2048",
        "-validity",
        "10000",
        "-dname",
        "CN=Android Debug,O=Android,C=US",
      ],
      { env, stdio: "inherit" },
    );
  }

  const alignedApk = rawApkPath.replace(/-unsigned\.apk$/, "-aligned.apk");
  const signedApk = rawApkPath.replace(/-unsigned\.apk$/, "-dev-signed.apk");

  execFileSync(zipalign, ["-f", "-p", "4", rawApkPath, alignedApk], {
    env,
    stdio: "inherit",
  });

  const signArgs = [
    "sign",
    "--ks",
    debugKeystore,
    "--ks-pass",
    "pass:android",
    "--ks-key-alias",
    "androiddebugkey",
    "--key-pass",
    "pass:android",
    "--out",
    signedApk,
    alignedApk,
  ];
  if (process.platform === "win32" && apksigner.endsWith(".bat")) {
    execFileSync("cmd.exe", ["/d", "/s", "/c", apksigner, ...signArgs], {
      env,
      stdio: "inherit",
    });
  } else {
    execFileSync(apksigner, signArgs, { env, stdio: "inherit" });
  }

  rmSync(alignedApk, { force: true });
  console.log(`[run-mobile] Signed release APK for device install: ${signedApk}`);
  return signedApk;
}

const installApkPath = ensureInstallableApk(apkPath);

// 4. Install and launch on the connected phone.
console.log(
  `[run-mobile] Installing and launching on ${ready.serial} (${ready.details || "device"})...`,
);
execFileSync(adbBin, ["-s", ready.serial, "install", "-r", installApkPath], {
  env,
  stdio: "inherit",
});
execFileSync(
  adbBin,
  [
    "-s",
    ready.serial,
    "shell",
    "am",
    "start",
    "-n",
    "dev.operon.client/.MainActivity",
  ],
  {
    env,
    stdio: "inherit",
  },
);
