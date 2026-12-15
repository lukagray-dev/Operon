/**
 * Pure TypeScript Myers O(ND) diff & unified hunk builder for WorkGroup file cards
 * (`apps/ui/src/ts/main-content/messages/asistant/work-group/diff-utils.ts`).
 *
 * Kept 100% DOM-free so diff computation and language detection are unit-testable in Node.
 */

export interface DiffLine {
  type: "del" | "add" | "context";
  content: string;
  oldLineNum?: number;
  newLineNum?: number;
}

export interface DiffHunk {
  header: string;
  oldStart: number;
  oldCount: number;
  newStart: number;
  newCount: number;
  lines: DiffLine[];
}

export interface DiffStats {
  insertions: number;
  deletions: number;
}

export interface DiffResult {
  hunks: DiffHunk[];
  stats: DiffStats;
}

interface RawEditOp {
  type: "insert" | "delete" | "equal";
  text: string;
}

/**
 * Computes shortest edit script between original lines `a` and modified lines `b`
 * using Eugene W. Myers' O(ND) difference algorithm.
 */
export function myersDiffLines(a: string[], b: string[]): RawEditOp[] {
  const n = a.length;
  const m = b.length;
  const max = n + m;

  if (n === 0) {
    return b.map((line) => ({ type: "insert", text: line }));
  }
  if (m === 0) {
    return a.map((line) => ({ type: "delete", text: line }));
  }

  const vOffset = max;
  const v = new Int32Array(2 * max + 1);
  const trace: Int32Array[] = [];

  for (let d = 0; d <= max; d += 1) {
    // Bound the trace for completely rewritten files. The fallback still
    // reconstructs both versions without allocating a quadratic trace.
    if ((d + 1) * v.byteLength > 32 * 1024 * 1024) break;
    trace.push(new Int32Array(v));

    for (let k = -d; k <= d; k += 2) {
      let x: number;
      if (k === -d || (k !== d && v[k - 1 + vOffset] < v[k + 1 + vOffset])) {
        x = v[k + 1 + vOffset];
      } else {
        x = v[k - 1 + vOffset] + 1;
      }

      let y = x - k;
      while (x < n && y < m && a[x] === b[y]) {
        x += 1;
        y += 1;
      }

      v[k + vOffset] = x;

      if (x >= n && y >= m) {
        return backtrackMyersPath(trace, a, b, d, max);
      }
    }
  }

  const fallback: RawEditOp[] = [];
  for (const line of a) fallback.push({ type: "delete", text: line });
  for (const line of b) fallback.push({ type: "insert", text: line });
  return fallback;
}

function backtrackMyersPath(
  trace: Int32Array[],
  a: string[],
  b: string[],
  d: number,
  max: number,
): RawEditOp[] {
  const ops: RawEditOp[] = [];
  let x = a.length;
  let y = b.length;

  for (let step = d; step > 0; step -= 1) {
    const v = trace[step];
    const k = x - y;

    const prevK = k === -step || (k !== step && v[k - 1 + max] < v[k + 1 + max]) ? k + 1 : k - 1;
    const prevX = v[prevK + max];
    const prevY = prevX - prevK;

    while (x > prevX && y > prevY) {
      x -= 1;
      y -= 1;
      ops.unshift({ type: "equal", text: a[x] });
    }

    if (x === prevX) {
      y -= 1;
      ops.unshift({ type: "insert", text: b[y] });
    } else {
      x -= 1;
      ops.unshift({ type: "delete", text: a[x] });
    }
  }

  while (x > 0 && y > 0) {
    x -= 1;
    y -= 1;
    ops.unshift({ type: "equal", text: a[x] });
  }

  return ops;
}

/** Groups raw edit operations into unified diff hunks with context lines. */
export function buildUnifiedHunks(
  ops: RawEditOp[],
  baseOldLine = 1,
  baseNewLine = 1,
  contextLines = 3,
): DiffResult {
  let oldLineCounter = baseOldLine;
  let newLineCounter = baseNewLine;
  const annotatedLines: DiffLine[] = [];
  let totalInsertions = 0;
  let totalDeletions = 0;

  for (const op of ops) {
    if (op.type === "equal") {
      annotatedLines.push({
        type: "context",
        content: op.text,
        oldLineNum: oldLineCounter++,
        newLineNum: newLineCounter++,
      });
    } else if (op.type === "delete") {
      annotatedLines.push({
        type: "del",
        content: op.text,
        oldLineNum: oldLineCounter++,
      });
      totalDeletions += 1;
    } else {
      annotatedLines.push({
        type: "add",
        content: op.text,
        newLineNum: newLineCounter++,
      });
      totalInsertions += 1;
    }
  }

  const changeIndices: number[] = [];
  for (let i = 0; i < annotatedLines.length; i += 1) {
    if (annotatedLines[i].type !== "context") {
      changeIndices.push(i);
    }
  }

  if (changeIndices.length === 0) {
    return {
      hunks: [
        {
          header: `@@ -${baseOldLine},${annotatedLines.length} +${baseNewLine},${annotatedLines.length} @@`,
          oldStart: baseOldLine,
          oldCount: annotatedLines.length,
          newStart: baseNewLine,
          newCount: annotatedLines.length,
          lines: annotatedLines,
        },
      ],
      stats: { insertions: 0, deletions: 0 },
    };
  }

  const ranges: Array<{ startIndex: number; endIndex: number }> = [];
  let current = {
    startIndex: Math.max(0, changeIndices[0] - contextLines),
    endIndex: Math.min(annotatedLines.length - 1, changeIndices[0] + contextLines),
  };

  for (let i = 1; i < changeIndices.length; i += 1) {
    const idx = changeIndices[i];
    const neededStart = Math.max(0, idx - contextLines);
    const neededEnd = Math.min(annotatedLines.length - 1, idx + contextLines);
    if (neededStart <= current.endIndex + 1) {
      current.endIndex = Math.max(current.endIndex, neededEnd);
    } else {
      ranges.push(current);
      current = { startIndex: neededStart, endIndex: neededEnd };
    }
  }
  ranges.push(current);

  const hunks: DiffHunk[] = ranges.map((r) => {
    const lines = annotatedLines.slice(r.startIndex, r.endIndex + 1);
    let oldCount = 0;
    let newCount = 0;
    let oldStart = baseOldLine;
    let newStart = baseNewLine;
    let firstOld = false;
    let firstNew = false;

    for (const l of lines) {
      if (l.type === "context") {
        oldCount += 1;
        newCount += 1;
        if (!firstOld && l.oldLineNum !== undefined) {
          oldStart = l.oldLineNum;
          firstOld = true;
        }
        if (!firstNew && l.newLineNum !== undefined) {
          newStart = l.newLineNum;
          firstNew = true;
        }
      } else if (l.type === "del") {
        oldCount += 1;
        if (!firstOld && l.oldLineNum !== undefined) {
          oldStart = l.oldLineNum;
          firstOld = true;
        }
      } else {
        newCount += 1;
        if (!firstNew && l.newLineNum !== undefined) {
          newStart = l.newLineNum;
          firstNew = true;
        }
      }
    }

    return {
      header: `@@ -${oldStart},${oldCount} +${newStart},${newCount} @@`,
      oldStart,
      oldCount,
      newStart,
      newCount,
      lines,
    };
  });

  return {
    hunks,
    stats: { insertions: totalInsertions, deletions: totalDeletions },
  };
}

/** Computes unified diff hunks between `oldText` and `newText`. */
export function computeDiffBetweenTexts(
  oldText: string,
  newText: string,
  startLine = 1,
  contextLines = 3,
): DiffResult {
  const oldLines = oldText.length > 0 ? oldText.split(/\r?\n/) : [];
  const newLines = newText.length > 0 ? newText.split(/\r?\n/) : [];
  return buildUnifiedHunks(myersDiffLines(oldLines, newLines), startLine, startLine, contextLines);
}

/** Computes a full-file creation diff where every line is an addition (`+`). */
export function computeWriteDiff(content: string, startLine = 1): DiffResult {
  const lines = content.length > 0 ? content.split(/\r?\n/) : [];
  const diffLines: DiffLine[] = lines.map((text, idx) => ({
    type: "add",
    content: text,
    newLineNum: startLine + idx,
  }));
  const count = diffLines.length;
  return {
    hunks: [
      {
        header: `@@ -0,0 +${startLine},${count} @@`,
        oldStart: 0,
        oldCount: 0,
        newStart: startLine,
        newCount: count,
        lines: diffLines,
      },
    ],
    stats: { insertions: count, deletions: 0 },
  };
}

/** Computes an append diff where appended lines are marked as additions (`+`). */
export function computeAppendDiff(appendText: string, startLine = 1): DiffResult {
  const lines = appendText.length > 0 ? appendText.split(/\r?\n/) : [];
  const diffLines: DiffLine[] = lines.map((text, idx) => ({
    type: "add",
    content: text,
    newLineNum: startLine + idx,
  }));
  const count = diffLines.length;
  return {
    hunks: [
      {
        header: `@@ +${startLine},${count} @@ (Appended)`,
        oldStart: startLine,
        oldCount: 0,
        newStart: startLine,
        newCount: count,
        lines: diffLines,
      },
    ],
    stats: { insertions: count, deletions: 0 },
  };
}

/** Maps a file path or filename to a Highlight.js language identifier. */
export function detectLanguageFromPath(filePath: string): string {
  if (!filePath) {
    return "text";
  }

  const extMatch = filePath.match(/\.([a-zA-Z0-9_-]+)$/);
  if (!extMatch) {
    const filename = filePath.split(/[/\\]/).pop()?.toLowerCase() ?? "";
    if (filename === "dockerfile") return "dockerfile";
    if (filename === "makefile") return "makefile";
    if (filename === "cargo.lock" || filename === "cargo.toml") return "toml";
    if (filename === "package.json") return "json";
    return "text";
  }

  switch (extMatch[1].toLowerCase()) {
    case "rs":
      return "rust";
    case "ts":
    case "mts":
    case "cts":
    case "tsx":
      return "typescript";
    case "js":
    case "mjs":
    case "cjs":
    case "jsx":
      return "javascript";
    case "py":
    case "pyw":
      return "python";
    case "json":
    case "jsonc":
      return "json";
    case "toml":
      return "toml";
    case "yaml":
    case "yml":
      return "yaml";
    case "css":
      return "css";
    case "scss":
    case "sass":
      return "scss";
    case "html":
    case "htm":
      return "html";
    case "xml":
    case "svg":
      return "xml";
    case "md":
    case "markdown":
      return "markdown";
    case "sh":
    case "bash":
    case "zsh":
      return "bash";
    case "ps1":
    case "psm1":
      return "powershell";
    case "c":
    case "h":
      return "c";
    case "cpp":
    case "hpp":
    case "cc":
    case "cxx":
      return "cpp";
    case "cs":
      return "csharp";
    case "go":
      return "go";
    case "java":
      return "java";
    case "kt":
    case "kts":
      return "kotlin";
    case "swift":
      return "swift";
    case "sql":
      return "sql";
    default:
      return "text";
  }
}
