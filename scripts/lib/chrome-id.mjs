/**
 * Computes Chromium's deterministic 32-char unpacked extension ID (`a`-`p`)
 * from an absolute extension directory path, matching `crx_file::id_util::GenerateIdForPath`.
 */

import { createHash } from "node:crypto";
import { existsSync } from "node:fs";

const HEX_TO_ALPHA = "abcdefghijklmnop";

/**
 * Hashes `canonicalPath` (UTF-16LE on Windows, UTF-8 on POSIX) and maps the
 * first 16 digest bytes (32 hex nibbles) to Chromium's `a`-`p` alphabet.
 *
 * @param {string} canonicalPath
 * @param {NodeJS.Platform} [platform]
 * @returns {string}
 */
export function computeChromeUnpackedId(canonicalPath, platform = process.platform) {
  const encoding = platform === "win32" ? "utf16le" : "utf8";
  const digest = createHash("sha256")
    .update(Buffer.from(canonicalPath, encoding))
    .digest();

  let id = "";
  for (let i = 0; i < 16; i++) {
    const byte = digest[i];
    id += HEX_TO_ALPHA[(byte >> 4) & 0x0f];
    id += HEX_TO_ALPHA[byte & 0x0f];
  }
  return id;
}

/**
 * Finds an installed Chromium-based browser executable (Chrome first, then Edge).
 *
 * @param {NodeJS.ProcessEnv} [env]
 * @returns {string | null}
 */
export function findChromeExecutable(env = process.env) {
  const candidates =
    process.platform === "win32"
      ? [
          `${env.ProgramFiles ?? "C:\\Program Files"}\\Google\\Chrome\\Application\\chrome.exe`,
          `${env["ProgramFiles(x86)"] ?? "C:\\Program Files (x86)"}\\Google\\Chrome\\Application\\chrome.exe`,
          `${env.LocalAppData ?? ""}\\Google\\Chrome\\Application\\chrome.exe`,
          `${env["ProgramFiles(x86)"] ?? "C:\\Program Files (x86)"}\\Microsoft\\Edge\\Application\\msedge.exe`,
          `${env.ProgramFiles ?? "C:\\Program Files"}\\Microsoft\\Edge\\Application\\msedge.exe`,
        ]
      : process.platform === "darwin"
        ? [
            "/Applications/Google Chrome.app/Contents/MacOS/Google Chrome",
            "/Applications/Microsoft Edge.app/Contents/MacOS/Microsoft Edge",
          ]
        : [
            "/usr/bin/google-chrome",
            "/usr/bin/chromium",
            "/usr/bin/chromium-browser",
            "/usr/bin/microsoft-edge",
          ];

  for (const candidate of candidates) {
    if (candidate && existsSync(candidate)) {
      return candidate;
    }
  }
  return null;
}
