/**
 * Tool File-Type Icon & Collapsed Diff Summary Resolver
 * (`apps/ui/src/ts/main-content/messages/asistant/work-group/tool-file-meta.ts`).
 *
 * Maps file paths interacted with by model tool calls (`read_files`, `edit_file`,
 * `write_file`, `view_media`) to their original-color SVGs under
 * `assets/icons/dev-tools/`, and computes concise `+insertions -deletions` counts
 * so both collapsed tool rows and expanded diff cards display consistent metrics.
 */

import { resolveAssetUrl } from "../../../../shared/host.js";
import { computeAppendDiff, computeDiffBetweenTexts, computeWriteDiff } from "./diff-utils.js";
import type { WorkGroupToolStatus } from "./types.js";

/** Base path (relative to `index.html`) where dev-tools SVG icons live. */
const DEV_TOOLS_ICON_SUBPATH = "assets/icons/dev-tools";

/**
 * Exact special-filename to dev-tools relative SVG path lookup.
 * Every target file listed here exists inside `apps/ui/src/assets/icons/dev-tools/`.
 */
const EXACT_FILENAME_ICONS: Readonly<Record<string, string>> = {
  dockerfile: "build-tools/docker.svg",
  "docker-compose.yml": "build-tools/docker.svg",
  "docker-compose.yaml": "build-tools/docker.svg",
  "compose.yml": "build-tools/docker.svg",
  "compose.yaml": "build-tools/docker.svg",
  "cmakelists.txt": "build-tools/cmake.svg",
  "cargo.toml": "language/toml.svg",
  "cargo.lock": "language/toml.svg",
  "package.json": "build-tools/nodejs.svg",
  "package-lock.json": "build-tools/nodejs.svg",
  "bun.lock": "build-tools/bun.svg",
  "bun.lockb": "build-tools/bun.svg",
  "deno.json": "build-tools/deno.svg",
  "deno.jsonc": "build-tools/deno.svg",
  "babel.config.js": "build-tools/babel.svg",
  "babel.config.json": "build-tools/babel.svg",
  ".babelrc": "build-tools/babel.svg",
  "build.gradle": "build-tools/gradle.svg",
  "build.gradle.kts": "build-tools/gradle.svg",
  "settings.gradle": "build-tools/gradle.svg",
  "pom.xml": "build-tools/maven.svg",
  "nginx.conf": "build-tools/nginx.svg",
  "nuxt.config.ts": "frameworks/nuxtjs.svg",
  "nuxt.config.js": "frameworks/nuxtjs.svg",
  "postcss.config.js": "frameworks/postcss.svg",
  "postcss.config.cjs": "frameworks/postcss.svg",
  "astro.config.mjs": "frameworks/astro.svg",
  "svelte.config.js": "frameworks/svelte.svg",
  "tsconfig.json": "language/typescript.svg",
  "tsconfig.test.json": "language/typescript.svg",
  "schema.prisma": "language/prisma.svg",
};

/**
 * File extension (without leading dot) to dev-tools relative SVG path lookup.
 * Preserves multi-part declaration suffixes (e.g. `d.ts`, `d.mts`, `d.cts`).
 */
const EXTENSION_ICONS: Readonly<Record<string, string>> = {
  rs: "language/rust.svg",
  "d.ts": "language/typescript.svg",
  "d.mts": "language/typescript.svg",
  "d.cts": "language/typescript.svg",
  ts: "language/typescript.svg",
  mts: "language/typescript.svg",
  cts: "language/typescript.svg",
  tsx: "frameworks/react.svg",
  jsx: "frameworks/react.svg",
  js: "language/javascript.svg",
  mjs: "language/javascript.svg",
  cjs: "language/javascript.svg",
  html: "language/html.svg",
  htm: "language/html.svg",
  css: "language/css3.svg",
  scss: "language/sass.svg",
  sass: "language/sass.svg",
  less: "language/less.svg",
  json: "language/json.svg",
  jsonc: "language/json.svg",
  toml: "language/toml.svg",
  yaml: "language/yaml.svg",
  yml: "language/yaml.svg",
  md: "language/markdown.svg",
  markdown: "language/markdown.svg",
  mdx: "language/markdown.svg",
  py: "language/python.svg",
  pyw: "language/python.svg",
  pyi: "language/python.svg",
  ipynb: "build-tools/jupyter.svg",
  sql: "language/sql.svg",
  sh: "language/bash.svg",
  bash: "language/bash.svg",
  zsh: "language/zsh.svg",
  fish: "language/fish.svg",
  ps1: "language/powershell.svg",
  psm1: "language/powershell.svg",
  psd1: "language/powershell.svg",
  bat: "language/msdos.svg",
  cmd: "language/msdos.svg",
  c: "language/c.svg",
  h: "language/c.svg",
  cpp: "language/cpp.svg",
  cc: "language/cpp.svg",
  cxx: "language/cpp.svg",
  hpp: "language/cpp.svg",
  hh: "language/cpp.svg",
  hxx: "language/cpp.svg",
  cs: "language/csharp.svg",
  fs: "language/fsharp.svg",
  fsx: "language/fsharp.svg",
  go: "language/go.svg",
  java: "language/java.svg",
  kt: "language/kotlin.svg",
  kts: "language/kotlin.svg",
  swift: "language/swift.svg",
  rb: "language/ruby.svg",
  php: "language/php.svg",
  dart: "language/dart.svg",
  lua: "language/lua.svg",
  luau: "language/luau.svg",
  r: "language/r.svg",
  jl: "language/julia.svg",
  scala: "language/scala.svg",
  sc: "language/scala.svg",
  zig: "language/zig.svg",
  nix: "language/nix.svg",
  tf: "language/terraform.svg",
  tfvars: "language/terraform.svg",
  xml: "language/xml.svg",
  svg: "language/xml.svg",
  plist: "language/xml.svg",
  graphql: "language/graphql.svg",
  gql: "language/graphql.svg",
  prisma: "language/prisma.svg",
  svelte: "frameworks/svelte.svg",
  vue: "frameworks/vuejs.svg",
  astro: "frameworks/astro.svg",
  wasm: "language/wasm.svg",
  tex: "language/tex.svg",
  sty: "language/tex.svg",
  latex: "language/latex.svg",
  ex: "language/elixir.svg",
  exs: "language/elixir.svg",
  erl: "language/erlang.svg",
  hrl: "language/erlang.svg",
  hs: "language/haskell.svg",
  lhs: "language/haskell.svg",
  ml: "language/ocaml.svg",
  mli: "language/ocaml.svg",
  clj: "language/clojure.svg",
  cljs: "language/clojurescript.svg",
  elm: "language/elm.svg",
  nim: "language/nim.svg",
  odin: "language/odin.svg",
  v: "language/vlang.svg",
  sol: "language/solidity.svg",
  vy: "language/vyper.svg",
  cmake: "build-tools/cmake.svg",
  gradle: "build-tools/gradle.svg",
  dockerfile: "build-tools/docker.svg",
  puml: "build-tools/uml.svg",
  uml: "build-tools/uml.svg",
};

/** Structured display payload for a WorkGroup timeline tool header. */
export interface ToolHeaderPresentation {
  /** True when rendering a structured file interaction (`Verb [Icon] Name +A -D`). */
  isFileTool: boolean;
  /** Leading action verb (e.g. `Reading`, `Read`, `Editing`, `Edited`, `Created`). */
  verb: string;
  /** Original-color dev-tools SVG asset path, or `null` when no file-type icon matches. */
  fileIconSrc: string | null;
  /** File basename (e.g. `atomic.rs`, `Cargo.toml`) for file tools; `null` otherwise. */
  fileName: string | null;
  /** Optional count suffix for multi-file operations (e.g. `(+2)`). */
  extraSuffix: string | null;
  /** Line insertion/deletion totals when the tool modifies files; `null` otherwise. */
  diffStats: { insertions: number; deletions: number } | null;
  /** Plain title for non-file tools (`run_command`, `web_search`, etc.). */
  fallbackTitle: string;
}

/** Resolves a file path to its original-color dev-tools SVG URL, or `null` if unmapped. */
export function resolveDevToolFileIcon(filePath: string): string | null {
  if (!filePath || typeof filePath !== "string") {
    return null;
  }
  const cleanPath = filePath.trim().replace(/#\d+.*$/, "");
  const baseName = cleanPath.split(/[/\\]/).pop()?.toLowerCase() ?? "";
  if (!baseName) {
    return null;
  }

  const exactRel = EXACT_FILENAME_ICONS[baseName];
  if (exactRel) {
    return resolveAssetUrl(`${DEV_TOOLS_ICON_SUBPATH}/${exactRel}`);
  }

  // Check multi-part TypeScript declaration extensions before single-dot fallback.
  for (const multiExt of ["d.ts", "d.mts", "d.cts"]) {
    if (baseName.endsWith(`.${multiExt}`)) {
      return resolveAssetUrl(`${DEV_TOOLS_ICON_SUBPATH}/${EXTENSION_ICONS[multiExt]}`);
    }
  }

  const lastDot = baseName.lastIndexOf(".");
  if (lastDot > 0 && lastDot < baseName.length - 1) {
    const ext = baseName.slice(lastDot + 1);
    const extRel = EXTENSION_ICONS[ext];
    if (extRel) {
      return resolveAssetUrl(`${DEV_TOOLS_ICON_SUBPATH}/${extRel}`);
    }
  }

  return null;
}

function parseJsonObjectSafe(raw: string): Record<string, unknown> {
  if (!raw) return {};
  try {
    let parsed: unknown = JSON.parse(raw);
    while (typeof parsed === "string") {
      parsed = JSON.parse(parsed);
    }
    return typeof parsed === "object" && parsed !== null && !Array.isArray(parsed)
      ? (parsed as Record<string, unknown>)
      : {};
  } catch {
    return {};
  }
}

function computeSingleModOpStats(
  toolName: string,
  op: Record<string, unknown>,
): { insertions: number; deletions: number } {
  const mode =
    typeof op.mode === "string"
      ? op.mode.toLowerCase()
      : op.append === true
        ? "append"
        : op.overwrite === true
          ? "overwrite"
          : "";
  if (
    toolName.includes("write") &&
    (mode === "create" || mode === "overwrite" || typeof op.content === "string")
  ) {
    const text = typeof op.content === "string" ? op.content : "";
    const diff = mode === "append" ? computeAppendDiff(text) : computeWriteDiff(text);
    return { insertions: diff.stats.insertions, deletions: diff.stats.deletions };
  }

  if (Array.isArray(op.edits) && op.edits.length > 0) {
    let insertions = 0;
    let deletions = 0;
    for (const rawHunk of op.edits as Array<Record<string, unknown>>) {
      const oldStr = String(rawHunk.old_string ?? rawHunk.old ?? "");
      const newStr = String(rawHunk.new_string ?? rawHunk.new ?? "");
      const diff = computeDiffBetweenTexts(oldStr, newStr);
      insertions += diff.stats.insertions;
      deletions += diff.stats.deletions;
    }
    return { insertions, deletions };
  }

  if (typeof op.old_string === "string" || typeof op.new_string === "string") {
    const diff = computeDiffBetweenTexts(
      typeof op.old_string === "string" ? op.old_string : "",
      typeof op.new_string === "string" ? op.new_string : "",
    );
    return { insertions: diff.stats.insertions, deletions: diff.stats.deletions };
  }

  return { insertions: 0, deletions: 0 };
}

/**
 * Computes aggregate `+insertions -deletions` across a file modification tool call
 * (`edit_file`, `write_file`, `memory_edit`, `memory_write`) for collapsed header summaries.
 */
export function computeToolEditDiffStats(
  toolName: string,
  argsJson: string,
): { insertions: number; deletions: number } | null {
  const lower = toolName.toLowerCase();
  if (!lower.includes("edit") && !lower.includes("write")) {
    return null;
  }

  const args = parseJsonObjectSafe(argsJson);
  if (Object.keys(args).length === 0) {
    return null;
  }

  const ops = Array.isArray(args.operations)
    ? (args.operations as Array<Record<string, unknown>>)
    : null;

  if (ops && ops.length > 0) {
    let insertions = 0;
    let deletions = 0;
    for (const op of ops) {
      const s = computeSingleModOpStats(lower, op);
      insertions += s.insertions;
      deletions += s.deletions;
    }
    return { insertions, deletions };
  }

  // Require at least one recognizable diff field so unfinished/empty args don't display `+0 -0`.
  const hasDiffFields =
    typeof args.content === "string" ||
    typeof args.old_string === "string" ||
    typeof args.new_string === "string" ||
    (Array.isArray(args.edits) && args.edits.length > 0);
  if (!hasDiffFields) {
    return null;
  }

  return computeSingleModOpStats(lower, args);
}

/** Builds display metadata (verb, dev-tools SVG icon, filename, colored diff summary) for a tool row. */
export function buildToolHeaderPresentation(
  toolName: string,
  argsJson: string,
  status: WorkGroupToolStatus,
  fallbackTitle = "",
): ToolHeaderPresentation {
  const n = toolName.toLowerCase();
  const args = parseJsonObjectSafe(argsJson);
  const isRunning = status === "running";

  if (n === "read_files" || n === "read_file" || n === "memory_read" || n === "view_media") {
    const paths = Array.isArray(args.paths) ? (args.paths as string[]) : [];
    const rawFirst = String(paths[0] ?? args.path ?? args.file ?? args.file_path ?? "");
    const cleanFirst = rawFirst.replace(/#\d+.*$/, "");
    const base = cleanFirst.split(/[/\\]/).pop() || "";
    const verb =
      n === "view_media" ? (isRunning ? "Viewing" : "Viewed") : isRunning ? "Reading" : "Read";

    if (base) {
      return {
        isFileTool: true,
        verb,
        fileIconSrc: resolveDevToolFileIcon(cleanFirst),
        fileName: base,
        extraSuffix: null,
        diffStats: null,
        fallbackTitle: fallbackTitle || `${verb} ${base}`,
      };
    }
  }

  if (n === "edit_file" || n === "memory_edit") {
    const ops = Array.isArray(args.operations)
      ? (args.operations as Array<Record<string, unknown>>)
      : [];
    const rawPath = String(
      ops[0]?.path ?? ops[0]?.file ?? args.path ?? args.file ?? args.file_path ?? "",
    );
    const base = rawPath.split(/[/\\]/).pop() || "";
    const verb = isRunning ? "Editing" : "Edited";

    if (base) {
      return {
        isFileTool: true,
        verb,
        fileIconSrc: resolveDevToolFileIcon(rawPath),
        fileName: base,
        extraSuffix: ops.length > 1 ? `(+${ops.length - 1})` : null,
        diffStats: computeToolEditDiffStats(n, argsJson),
        fallbackTitle: fallbackTitle || `${verb} ${base}`,
      };
    }
  }

  if (n === "write_file" || n === "memory_write") {
    const ops = Array.isArray(args.operations)
      ? (args.operations as Array<Record<string, unknown>>)
      : [];
    const firstOp = ops[0] ?? args;
    const rawPath = String(firstOp.path ?? firstOp.file ?? args.path ?? args.file_path ?? "");
    const base = rawPath.split(/[/\\]/).pop() || "";
    const mode =
      typeof firstOp.mode === "string"
        ? firstOp.mode.toLowerCase()
        : firstOp.append === true
          ? "append"
          : firstOp.overwrite === true
            ? "overwrite"
            : "";
    const verb =
      mode === "create"
        ? isRunning
          ? "Creating"
          : "Created"
        : mode === "append"
          ? isRunning
            ? "Appending"
            : "Appended"
          : isRunning
            ? "Writing"
            : "Wrote";

    if (base) {
      return {
        isFileTool: true,
        verb,
        fileIconSrc: resolveDevToolFileIcon(rawPath),
        fileName: base,
        extraSuffix: ops.length > 1 ? `(+${ops.length - 1})` : null,
        diffStats: computeToolEditDiffStats(n, argsJson),
        fallbackTitle: fallbackTitle || `${verb} ${base}`,
      };
    }
  }

  return {
    isFileTool: false,
    verb: "",
    fileIconSrc: null,
    fileName: null,
    extraSuffix: null,
    diffStats: null,
    fallbackTitle: fallbackTitle || `Running ${toolName}`,
  };
}

/**
 * Determines whether a vertical wheel event inside an opened tool card viewport
 * should chain out to the parent conversation scroll container instead of stalling
 * inside the card (when there is no vertical overflow or at top/bottom bounds).
 */
export function shouldChainWheelToConversation(metrics: {
  scrollTop: number;
  scrollHeight: number;
  clientHeight: number;
  deltaY: number;
  deltaX: number;
}): boolean {
  const { scrollTop, scrollHeight, clientHeight, deltaY, deltaX } = metrics;
  if (deltaY === 0 || Math.abs(deltaY) < Math.abs(deltaX)) {
    return false;
  }
  const maxScroll = scrollHeight - clientHeight;
  // Subpixel tolerance (1.5px) handles Windows 125%/150% DPI rounding where cards
  // that visually fit still report 1px overflow.
  if (maxScroll <= 1.5) {
    return true;
  }
  const atTop = scrollTop <= 0.5 && deltaY < 0;
  const atBottom = scrollTop >= maxScroll - 0.5 && deltaY > 0;
  return atTop || atBottom;
}
