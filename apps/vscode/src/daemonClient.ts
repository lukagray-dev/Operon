/**
 * Child-process stdio bridge connecting the VS Code extension host to `operon --stdio`.
 *
 * Correlates concurrent JSON-RPC 2.0 replies by `id` (zero FIFO assumption) and
 * broadcasts unsolicited notifications (`storage.changed`, `session.event`) to
 * subscribed Webviews.
 *
 * Kept free of `vscode` API imports so it can be unit- and integration-tested
 * directly under Node against the compiled Rust daemon binary.
 */

import { spawn, type ChildProcessWithoutNullStreams } from "node:child_process";
import { existsSync } from "node:fs";
import { resolve } from "node:path";

interface PendingRequest {
  resolve: (reply: string) => void;
  reject: (err: Error) => void;
  timer: ReturnType<typeof setTimeout>;
}

const DEFAULT_CALL_TIMEOUT_MS = 120_000;

function toIdKey(id: unknown): string | null {
  if (typeof id === "number" && Number.isFinite(id)) {
    return `n:${id}`;
  }
  if (typeof id === "string" && id.length > 0) {
    return `s:${id}`;
  }
  return null;
}

/**
 * Resolves the `operon` executable path in priority order:
 * 1. Explicit override (tests / custom user setting)
 * 2. Bundled extension binary (`<extensionRoot>/bin/operon[.exe]`)
 * 3. Monorepo Cargo target directories (Extension Development Host convenience)
 * 4. System `PATH` fallback
 */
export function resolveDaemonBinary(extensionRoot: string, explicitPath?: string): string {
  if (explicitPath && existsSync(explicitPath)) {
    return explicitPath;
  }

  const binName = process.platform === "win32" ? "operon.exe" : "operon";
  const candidates = [
    resolve(extensionRoot, "bin", binName),
    resolve(extensionRoot, "..", "..", "target", "release", binName),
    resolve(extensionRoot, "..", "..", "target", "debug", binName),
  ];

  for (const candidate of candidates) {
    if (existsSync(candidate)) {
      return candidate;
    }
  }

  return binName;
}

/** Manages a single `operon --stdio` child process with ID-correlated multiplexing. */
export class DaemonClient {
  private readonly binaryPath: string;
  private child: ChildProcessWithoutNullStreams | null = null;
  private stdoutBuffer = "";
  private readonly pending = new Map<string, PendingRequest>();
  private readonly notificationListeners = new Set<(rawNotification: string) => void>();

  constructor(binaryPath: string) {
    this.binaryPath = binaryPath;
  }

  /** Subscribes to unsolicited JSON-RPC 2.0 notifications emitted by `operon`. */
  onNotification(listener: (rawNotification: string) => void): () => void {
    this.notificationListeners.add(listener);
    return () => {
      this.notificationListeners.delete(listener);
    };
  }

  private handleStdoutLine(line: string): void {
    let parsed: { id?: unknown } | null = null;
    try {
      parsed = JSON.parse(line) as { id?: unknown };
    } catch {
      return;
    }

    const key = parsed ? toIdKey(parsed.id) : null;
    if (key && this.pending.has(key)) {
      const entry = this.pending.get(key);
      this.pending.delete(key);
      if (entry) {
        clearTimeout(entry.timer);
        entry.resolve(line);
      }
      return;
    }

    if (!key) {
      for (const listener of this.notificationListeners) {
        listener(line);
      }
    }
  }

  /** Lazily spawns `operon --stdio` and wires line-buffered stdout framing. */
  private ensureStarted(): ChildProcessWithoutNullStreams {
    if (this.child && !this.child.killed) {
      return this.child;
    }

    const proc = spawn(this.binaryPath, ["--stdio", "--host", "vscode"], {
      stdio: ["pipe", "pipe", "pipe"],
    });

    proc.stdout.setEncoding("utf8");
    proc.stdout.on("data", (chunk: string) => {
      this.stdoutBuffer += chunk;
      let newlineIdx = this.stdoutBuffer.indexOf("\n");
      while (newlineIdx !== -1) {
        const line = this.stdoutBuffer.slice(0, newlineIdx).trim();
        this.stdoutBuffer = this.stdoutBuffer.slice(newlineIdx + 1);
        if (line.length > 0) {
          this.handleStdoutLine(line);
        }
        newlineIdx = this.stdoutBuffer.indexOf("\n");
      }
    });

    const failPending = (reason: string): void => {
      for (const [key, item] of this.pending.entries()) {
        clearTimeout(item.timer);
        this.pending.delete(key);
        item.reject(new Error(reason));
      }
      this.child = null;
      this.stdoutBuffer = "";
    };

    proc.on("error", (err: Error) => {
      failPending(`operon daemon failed to start (${this.binaryPath}): ${err.message}`);
    });

    proc.on("close", (code: number | null) => {
      failPending(`operon daemon exited with code ${code ?? "null"}`);
    });

    this.child = proc;
    return proc;
  }

  /** Sends one raw JSON-RPC 2.0 request line and resolves with its ID-correlated reply line. */
  sendRaw(payload: string): Promise<string> {
    const proc = this.ensureStarted();
    const compact = payload.replace(/[\r\n]/g, "");

    let idKey: string | null = null;
    try {
      const parsed = JSON.parse(compact) as { id?: unknown };
      idKey = toIdKey(parsed.id);
    } catch {
      // Malformed JSON still goes to daemon, which replies with `id: null` parse error.
    }

    if (!idKey) {
      return new Promise<string>((resolvePromise, rejectPromise) => {
        proc.stdin.write(`${compact}\n`, "utf8", (err) => {
          if (err) {
            rejectPromise(err);
          } else {
            resolvePromise("");
          }
        });
      });
    }

    const correlationKey = idKey;
    return new Promise<string>((resolvePromise, rejectPromise) => {
      const timer = setTimeout(() => {
        this.pending.delete(correlationKey);
        rejectPromise(new Error(`operon daemon RPC timed out (${correlationKey})`));
      }, DEFAULT_CALL_TIMEOUT_MS);

      this.pending.set(correlationKey, {
        resolve: resolvePromise,
        reject: rejectPromise,
        timer,
      });

      proc.stdin.write(`${compact}\n`, "utf8", (err) => {
        if (err) {
          const entry = this.pending.get(correlationKey);
          if (entry) {
            clearTimeout(entry.timer);
            this.pending.delete(correlationKey);
          }
          rejectPromise(err);
        }
      });
    });
  }

  /** Terminates the child daemon cleanly when the VS Code extension deactivates. */
  dispose(): void {
    for (const [key, item] of this.pending.entries()) {
      clearTimeout(item.timer);
      this.pending.delete(key);
      item.reject(new Error("DaemonClient disposed"));
    }
    const proc = this.child;
    if (proc && !proc.killed) {
      // Close stdin first so `operon` runs graceful shutdown (Firebase `online: false`, P2P `Bye`).
      proc.stdin.end();
      const killTimer = setTimeout(() => {
        if (!proc.killed) {
          proc.kill();
        }
      }, 1500);
      proc.once("close", () => clearTimeout(killTimer));
    }
    this.child = null;
  }
}
