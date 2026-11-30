/**
 * Child-process stdio bridge connecting the VS Code extension host to `operon --stdio`.
 *
 * Kept free of `vscode` API imports so it can be unit- and integration-tested
 * directly under Node against the compiled Rust daemon binary.
 */

import { spawn, type ChildProcessWithoutNullStreams } from "node:child_process";
import { existsSync } from "node:fs";
import { resolve } from "node:path";

interface QueuedRequest {
  resolve: (reply: string) => void;
  reject: (err: Error) => void;
}

/**
 * Resolves the `operon` executable path in priority order:
 * 1. Explicit override (tests / custom user setting)
 * 2. Bundled extension binary (`<extensionRoot>/bin/operon[.exe]`)
 * 3. Monorepo Cargo target directories (Extension Development Host convenience)
 * 4. System `PATH` fallback
 */
export function resolveDaemonBinary(
  extensionRoot: string,
  explicitPath?: string,
): string {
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

/** Manages a single `operon --stdio` child process with FIFO line correlation. */
export class DaemonClient {
  private readonly binaryPath: string;
  private child: ChildProcessWithoutNullStreams | null = null;
  private stdoutBuffer = "";
  private readonly queue: QueuedRequest[] = [];

  constructor(binaryPath: string) {
    this.binaryPath = binaryPath;
  }

  /** Lazily spawns `operon --stdio` and wires line-buffered stdout framing. */
  private ensureStarted(): ChildProcessWithoutNullStreams {
    if (this.child && !this.child.killed) {
      return this.child;
    }

    const proc = spawn(this.binaryPath, ["--stdio"], {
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
          const next = this.queue.shift();
          next?.resolve(line);
        }
        newlineIdx = this.stdoutBuffer.indexOf("\n");
      }
    });

    const failPending = (reason: string): void => {
      while (this.queue.length > 0) {
        const item = this.queue.shift();
        item?.reject(new Error(reason));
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

  /** Sends one raw JSON-RPC 2.0 request line and resolves with the reply line. */
  sendRaw(payload: string): Promise<string> {
    const proc = this.ensureStarted();
    const compact = payload.replace(/[\r\n]/g, "");

    return new Promise<string>((resolvePromise, rejectPromise) => {
      this.queue.push({ resolve: resolvePromise, reject: rejectPromise });
      proc.stdin.write(`${compact}\n`, "utf8", (err) => {
        if (err) {
          const idx = this.queue.findIndex((q) => q.resolve === resolvePromise);
          if (idx !== -1) {
            this.queue.splice(idx, 1);
          }
          rejectPromise(err);
        }
      });
    });
  }

  /** Terminates the child daemon cleanly when the VS Code extension deactivates. */
  dispose(): void {
    if (this.child && !this.child.killed) {
      this.child.kill();
    }
    this.child = null;
  }
}
