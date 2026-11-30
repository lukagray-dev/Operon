/**
 * Pure helpers for Android NDK/ADB discovery, `adb devices -l` parsing,
 * and locating built Tauri Android APKs.
 */

import { existsSync, readdirSync, statSync } from "node:fs";
import { join, resolve } from "node:path";

/**
 * Parses `adb devices -l` output into structured entries.
 * Distinguishes authorized `device` entries, `unauthorized` prompts, and emulators.
 *
 * @param {string} output
 * @returns {Array<{serial: string, state: string, isEmulator: boolean, details: string}>}
 */
export function parseAdbDevices(output) {
  const devices = [];
  for (const rawLine of output.split(/\r?\n/)) {
    const line = rawLine.trim();
    if (!line || line.startsWith("List of devices attached") || line.startsWith("*")) {
      continue;
    }

    const parts = line.split(/\s+/);
    if (parts.length < 2) {
      continue;
    }

    const serial = parts[0];
    const state = parts[1];
    const details = parts.slice(2).join(" ");
    const isEmulator = serial.startsWith("emulator-");

    devices.push({ serial, state, isEmulator, details });
  }
  return devices;
}

/**
 * Selects the best USB-debugging physical device first, falling back to an
 * online emulator if no physical phone is attached.
 *
 * @param {Array<{serial: string, state: string, isEmulator: boolean, details: string}>} devices
 */
export function selectTargetDevice(devices) {
  const unauthorized = devices.filter((d) => d.state === "unauthorized");
  const online = devices.filter((d) => d.state === "device");
  const physical = online.find((d) => !d.isEmulator);
  return {
    ready: physical ?? online[0] ?? null,
    unauthorized,
  };
}

/**
 * Resolves `NDK_HOME` automatically from `$ANDROID_HOME/ndk/<newest>` if unset.
 *
 * @param {NodeJS.ProcessEnv} env
 * @returns {string | null}
 */
export function resolveNdkHome(env) {
  if (env.NDK_HOME && existsSync(env.NDK_HOME)) {
    return env.NDK_HOME;
  }

  const sdkRoot = env.ANDROID_HOME || env.ANDROID_SDK_ROOT;
  if (!sdkRoot) {
    return null;
  }

  const ndkParent = resolve(sdkRoot, "ndk");
  if (!existsSync(ndkParent)) {
    return null;
  }

  const versions = readdirSync(ndkParent)
    .filter((entry) => statSync(join(ndkParent, entry)).isDirectory())
    .sort()
    .reverse();

  return versions.length > 0 ? join(ndkParent, versions[0]) : null;
}

/**
 * Resolves the `adb` binary path from `$ANDROID_HOME/platform-tools` or `PATH`.
 *
 * @param {NodeJS.ProcessEnv} env
 * @returns {string}
 */
export function resolveAdbBinary(env) {
  const binName = process.platform === "win32" ? "adb.exe" : "adb";
  const sdkRoot = env.ANDROID_HOME || env.ANDROID_SDK_ROOT;
  if (sdkRoot) {
    const candidate = resolve(sdkRoot, "platform-tools", binName);
    if (existsSync(candidate)) {
      return candidate;
    }
  }
  return binName;
}

/**
 * Recursively finds the most recently modified `.apk` file under `apkDir`
 * matching the requested build `variant` (`"debug"` or `"release"`).
 *
 * @param {string} apkDir
 * @param {"debug" | "release"} [variant]
 * @returns {string | null}
 */
export function findLatestApk(apkDir, variant) {
  if (!existsSync(apkDir)) {
    return null;
  }

  let latestPath = null;
  let latestMtime = -1;

  const walk = (dir) => {
    for (const entry of readdirSync(dir)) {
      const full = join(dir, entry);
      const st = statSync(full);
      if (st.isDirectory()) {
        walk(full);
      } else if (entry.endsWith(".apk") && !entry.endsWith("-dev-signed.apk")) {
        if (variant && !dir.endsWith(`/${variant}`) && !dir.endsWith(`\\${variant}`)) {
          continue;
        }
        if (st.mtimeMs > latestMtime) {
          latestMtime = st.mtimeMs;
          latestPath = full;
        }
      }
    }
  };

  walk(apkDir);
  return latestPath;
}

/**
 * Resolves a tool binary inside `$ANDROID_HOME/build-tools/<newest>/`.
 *
 * @param {NodeJS.ProcessEnv} env
 * @param {string} toolBaseName
 * @returns {string | null}
 */
export function resolveBuildTool(env, toolBaseName) {
  const sdkRoot = env.ANDROID_HOME || env.ANDROID_SDK_ROOT;
  if (!sdkRoot) {
    return null;
  }

  const btDir = resolve(sdkRoot, "build-tools");
  if (!existsSync(btDir)) {
    return null;
  }

  const versions = readdirSync(btDir)
    .filter((entry) => statSync(join(btDir, entry)).isDirectory())
    .sort()
    .reverse();

  const candidates =
    process.platform === "win32"
      ? [`${toolBaseName}.bat`, `${toolBaseName}.exe`, toolBaseName]
      : [toolBaseName];

  for (const ver of versions) {
    for (const fileName of candidates) {
      const full = join(btDir, ver, fileName);
      if (existsSync(full)) {
        return full;
      }
    }
  }
  return null;
}
