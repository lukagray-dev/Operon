/**
 * Lightweight zero-dependency `.env` loader for Operon Node build/run scripts.
 *
 * Explicit process environment variables (such as CI / GitHub Actions Secrets)
 * always win over `.env`.
 */

import { existsSync, readFileSync } from "node:fs";
import { resolve } from "node:path";

/** Parses `.env` content into key/value pairs without mutating `process.env`. */
export function parseDotEnv(raw) {
  const entries = {};
  for (const rawLine of raw.split(/\r?\n/)) {
    const line = rawLine.trim();
    if (!line || line.startsWith("#")) {
      continue;
    }
    const body = line.startsWith("export ") ? line.slice("export ".length).trim() : line;
    const eqIndex = body.indexOf("=");
    if (eqIndex <= 0) {
      continue;
    }
    const key = body.slice(0, eqIndex).trim();
    if (!key) {
      continue;
    }
    let val = body.slice(eqIndex + 1).trim();
    if (
      val.length >= 2 &&
      ((val.startsWith('"') && val.endsWith('"')) || (val.startsWith("'") && val.endsWith("'")))
    ) {
      val = val.slice(1, -1);
    }
    entries[key] = val;
  }
  return entries;
}

/** Loads `<repoRoot>/.env` into `process.env` for keys not already set in the environment. */
export function loadRepoEnv(repoRoot) {
  const envPath = resolve(repoRoot, ".env");
  if (!existsSync(envPath)) {
    return;
  }
  const parsed = parseDotEnv(readFileSync(envPath, "utf8"));
  for (const [key, value] of Object.entries(parsed)) {
    if (!process.env[key]?.trim() && value.trim()) {
      process.env[key] = value.trim();
    }
  }
}
