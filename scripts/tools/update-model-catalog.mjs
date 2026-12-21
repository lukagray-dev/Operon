/**
 * Update Model Catalog Dataset for Operon
 *
 * Downloads and synchronizes model context window specifications, max output
 * token limits, and multimodal (vision/video) capability flags from upstream
 * AI provider registries (LiteLLM and OpenRouter) into:
 *   crates/operon-rs/src/providers/data/models.json
 *
 * Uses built-in Node `fetch` (zero external npm dependencies) and atomic
 * temp-file replacement so `models.json` is never left truncated or wiped if
 * upstream fetches fail.
 *
 * Usage:
 *   node scripts/tools/update-model-catalog.mjs [--dry-run]
 */

import { mkdirSync, renameSync, rmSync, writeFileSync } from "node:fs";
import { dirname, resolve } from "node:path";
import { fileURLToPath, pathToFileURL } from "node:url";

const __dirname = dirname(fileURLToPath(import.meta.url));
const repoRoot = resolve(__dirname, "..", "..");

export const DEFAULT_TARGET_FILE = resolve(
  repoRoot,
  "crates",
  "operon-rs",
  "src",
  "providers",
  "data",
  "models.json",
);

export const LITELLM_CATALOG_URL =
  "https://raw.githubusercontent.com/BerriAI/litellm/main/model_prices_and_context_window.json";
export const OPENROUTER_CATALOG_URL = "https://openrouter.ai/api/v1/models";

const DEFAULT_MAX_OUTPUT_TOKENS = 8192;
const DEFAULT_OPENROUTER_CONTEXT = 128000;

/**
 * Registers a model entry under both its canonical lowercase key and its
 * vendor-stripped short alias (e.g. `openai/gpt-4o` -> `gpt-4o`) without
 * overwriting an already-registered short alias.
 */
function registerModelEntry(modelsMap, rawId, entry) {
  const canonicalKey = rawId.trim().toLowerCase();
  if (!canonicalKey) {
    return;
  }

  modelsMap[canonicalKey] = entry;

  const slashIdx = canonicalKey.indexOf("/");
  if (slashIdx !== -1) {
    const shortName = canonicalKey.slice(slashIdx + 1).trim();
    if (shortName && !Object.hasOwn(modelsMap, shortName)) {
      modelsMap[shortName] = entry;
    }
  }
}

/**
 * Parses a positive integer safely; returns `null` if invalid or non-positive.
 */
function toPositiveInt(value) {
  if (typeof value !== "number" || !Number.isFinite(value)) {
    return null;
  }
  const intVal = Math.trunc(value);
  return intVal > 0 ? intVal : null;
}

/**
 * Builds the normalized `ModelSpec` record stored in `models.json`.
 * Optional capability flags are included only when `true` to keep the embedded
 * catalog compact for Mobile/Desktop binary size budgets.
 */
function buildCatalogEntry(contextWindow, maxOutputTokens, supportsVision, supportsVideo) {
  const entry = {
    context_window: contextWindow,
    max_output_tokens: maxOutputTokens ?? DEFAULT_MAX_OUTPUT_TOKENS,
  };
  if (supportsVision) {
    entry.supports_vision = true;
  }
  if (supportsVideo) {
    entry.supports_video = true;
  }
  return entry;
}

/**
 * Ingests LiteLLM's `model_prices_and_context_window.json` payload into `modelsMap`.
 */
export function ingestLitellmCatalog(litellmData, modelsMap = {}) {
  if (!litellmData || typeof litellmData !== "object" || Array.isArray(litellmData)) {
    return modelsMap;
  }

  for (const [modelId, info] of Object.entries(litellmData)) {
    if (!info || typeof info !== "object" || Array.isArray(info) || modelId === "sample_spec") {
      continue;
    }

    const ctx = toPositiveInt(info.max_input_tokens) ?? toPositiveInt(info.max_tokens);
    if (!ctx) {
      continue;
    }

    const maxOut = toPositiveInt(info.max_output_tokens) ?? DEFAULT_MAX_OUTPUT_TOKENS;
    const supportsVision = info.supports_vision === true;
    const supportsVideo = info.supports_video_input === true || info.supports_video === true;

    registerModelEntry(
      modelsMap,
      modelId,
      buildCatalogEntry(ctx, maxOut, supportsVision, supportsVideo),
    );
  }

  return modelsMap;
}

/**
 * Ingests OpenRouter's `/api/v1/models` payload into `modelsMap`.
 * OpenRouter entries take precedence on overlapping canonical keys because they
 * reflect live release metadata.
 */
export function ingestOpenRouterCatalog(openrouterData, modelsMap = {}) {
  const items = Array.isArray(openrouterData?.data) ? openrouterData.data : [];

  for (const item of items) {
    if (!item || typeof item !== "object" || typeof item.id !== "string" || !item.id.trim()) {
      continue;
    }

    const ctx = toPositiveInt(item.context_length) ?? DEFAULT_OPENROUTER_CONTEXT;
    const maxOut =
      toPositiveInt(item.top_provider?.max_completion_tokens) ?? DEFAULT_MAX_OUTPUT_TOKENS;

    const inputModalities = Array.isArray(item.architecture?.input_modalities)
      ? item.architecture.input_modalities.map((m) => String(m).toLowerCase())
      : [];
    const modalityStr =
      typeof item.architecture?.modality === "string"
        ? item.architecture.modality.toLowerCase()
        : "";

    const supportsVision =
      inputModalities.includes("image") || modalityStr.includes("image");
    const supportsVideo =
      inputModalities.includes("video") || modalityStr.includes("video");

    registerModelEntry(
      modelsMap,
      item.id,
      buildCatalogEntry(ctx, maxOut, supportsVision, supportsVideo),
    );
  }

  return modelsMap;
}

/**
 * Returns a new object with top-level keys sorted lexicographically for
 * deterministic diffs in Git.
 */
export function sortCatalogKeys(modelsMap) {
  const sorted = {};
  for (const key of Object.keys(modelsMap).sort()) {
    sorted[key] = modelsMap[key];
  }
  return sorted;
}

/**
 * Downloads and parses a JSON payload from `url` with timeout and status checks.
 * Returns `null` on network or parse failure so the caller can decide whether to abort.
 */
async function fetchJson(url, description, timeoutMs = 30_000) {
  console.log(`[*] Fetching ${description} from ${url}...`);
  const controller = new AbortController();
  const timer = setTimeout(() => controller.abort(), timeoutMs);

  try {
    const response = await fetch(url, {
      headers: {
        "User-Agent": "Operon-Model-Catalog-Sync/1.0",
        Accept: "application/json",
      },
      signal: controller.signal,
    });
    if (!response.ok) {
      throw new Error(`HTTP ${response.status} ${response.statusText}`);
    }
    return await response.json();
  } catch (err) {
    console.error(
      `[!] Error fetching ${description}: ${err instanceof Error ? err.message : String(err)}`,
    );
    return null;
  } finally {
    clearTimeout(timer);
  }
}

/**
 * Atomically writes `sortedCatalog` to `targetFile` via a temporary sibling file.
 */
export function writeCatalogAtomically(targetFile, sortedCatalog) {
  const parentDir = dirname(targetFile);
  mkdirSync(parentDir, { recursive: true });

  const tmpFile = resolve(parentDir, `.models.json.tmp-${process.pid}-${Date.now()}`);
  try {
    writeFileSync(tmpFile, `${JSON.stringify(sortedCatalog, null, 2)}\n`, "utf8");
    renameSync(tmpFile, targetFile);
  } catch (err) {
    rmSync(tmpFile, { force: true });
    throw err;
  }
}

/**
 * Runs the full upstream catalog sync pipeline.
 */
export async function syncModelCatalog({
  targetFile = DEFAULT_TARGET_FILE,
  dryRun = false,
  fetchFn = fetchJson,
} = {}) {
  const modelsMap = {};

  const litellmData = await fetchFn(LITELLM_CATALOG_URL, "LiteLLM model registry");
  if (litellmData) {
    ingestLitellmCatalog(litellmData, modelsMap);
  }
  const litellmCount = Object.keys(modelsMap).length;
  console.log(`[+] Loaded ${litellmCount} model specs from LiteLLM.`);

  const openrouterData = await fetchFn(OPENROUTER_CATALOG_URL, "OpenRouter model catalog");
  if (openrouterData) {
    ingestOpenRouterCatalog(openrouterData, modelsMap);
  }

  const totalCount = Object.keys(modelsMap).length;
  if (totalCount === 0) {
    throw new Error(
      "Both upstream model registries returned zero models; leaving existing models.json untouched.",
    );
  }

  const sortedCatalog = sortCatalogKeys(modelsMap);
  console.log(`[+] Total indexed models across all providers: ${totalCount}`);

  if (dryRun) {
    console.log(`[dry-run] Skipped writing ${targetFile}.`);
    return { totalCount, written: false };
  }

  writeCatalogAtomically(targetFile, sortedCatalog);
  console.log(`[OK] Successfully wrote ${totalCount} models to:\n    ${targetFile}`);
  return { totalCount, written: true };
}

const isEntrypoint =
  process.argv[1] && import.meta.url === pathToFileURL(resolve(process.argv[1])).href;

if (isEntrypoint) {
  const dryRun = process.argv.includes("--dry-run");
  syncModelCatalog({ dryRun }).catch((err) => {
    console.error(`[update-model-catalog] ${err instanceof Error ? err.message : String(err)}`);
    process.exit(1);
  });
}
