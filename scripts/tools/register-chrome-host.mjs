/**
 * Registers the `dev.operon.host` Chrome/Edge Native Messaging host manifest.
 *
 * Usage:
 *   node scripts/tools/register-chrome-host.mjs <CHROME_EXTENSION_ID>
 */

import { execFileSync } from "node:child_process";
import { existsSync, mkdirSync, readFileSync, writeFileSync } from "node:fs";
import { homedir } from "node:os";
import { dirname, resolve } from "node:path";
import { fileURLToPath } from "node:url";

const extensionId = process.argv[2];
if (!extensionId || !/^[a-p]{32}$/.test(extensionId)) {
  console.error(
    "Usage: node scripts/tools/register-chrome-host.mjs <32-char-extension-id>",
  );
  process.exit(1);
}

const __dirname = dirname(fileURLToPath(import.meta.url));
const repoRoot = resolve(__dirname, "..", "..");
const isWin = process.platform === "win32";
const binName = isWin ? "operon.exe" : "operon";
const daemonPath = resolve(repoRoot, "apps", "chrome", "bin", binName);

if (!existsSync(daemonPath)) {
  console.error(
    `Missing ${daemonPath}. Run "node scripts/build/build-all.mjs" first.`,
  );
  process.exit(1);
}

const templatePath = resolve(
  repoRoot,
  "apps",
  "chrome",
  "native-host",
  "dev.operon.host.json.template",
);
const manifestJson = readFileSync(templatePath, "utf8")
  .replace("__OPERON_BIN_PATH__", daemonPath.replace(/\\/g, "\\\\"))
  .replace("__EXTENSION_ID__", extensionId);

const outManifest = resolve(
  repoRoot,
  "apps",
  "chrome",
  "bin",
  "dev.operon.host.json",
);
mkdirSync(dirname(outManifest), { recursive: true });
writeFileSync(outManifest, manifestJson, "utf8");

if (isWin) {
  for (const regKey of [
    "HKCU\\Software\\Google\\Chrome\\NativeMessagingHosts\\dev.operon.host",
    "HKCU\\Software\\Microsoft\\Edge\\NativeMessagingHosts\\dev.operon.host",
  ]) {
    execFileSync("reg", ["add", regKey, "/ve", "/t", "REG_SZ", "/d", outManifest, "/f"], {
      stdio: "inherit",
    });
  }
  console.log(`[register-chrome-host] Registered Windows Native Messaging host -> ${outManifest}`);
} else if (process.platform === "darwin") {
  for (const dir of [
    resolve(homedir(), "Library/Application Support/Google/Chrome/NativeMessagingHosts"),
    resolve(homedir(), "Library/Application Support/Microsoft Edge/NativeMessagingHosts"),
  ]) {
    mkdirSync(dir, { recursive: true });
    writeFileSync(resolve(dir, "dev.operon.host.json"), manifestJson, "utf8");
  }
  console.log("[register-chrome-host] Installed macOS Native Messaging host manifests.");
} else {
  for (const dir of [
    resolve(homedir(), ".config/google-chrome/NativeMessagingHosts"),
    resolve(homedir(), ".config/microsoft-edge/NativeMessagingHosts"),
  ]) {
    mkdirSync(dir, { recursive: true });
    writeFileSync(resolve(dir, "dev.operon.host.json"), manifestJson, "utf8");
  }
  console.log("[register-chrome-host] Installed Linux Native Messaging host manifests.");
}
