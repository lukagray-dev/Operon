/**
 * Rolling terminal output capture for VS Code using stable shell-integration events
 * (`vscode.window.onDidStartTerminalShellExecution`, stabilized in VS Code 1.93+).
 *
 * Guarded at runtime so older VS Code hosts / `@types/vscode ^1.90.0` compile and run safely.
 */

import type * as vscode from "vscode";

const ANSI_ESCAPE_RE = /\u001b\[[0-9;?]*[ -/]*[@-~]|\u001b\][^\u0007]*(?:\u0007|\u001b\\)/g;

export interface TerminalRecentSnapshot {
  text: string;
  lineCount: number;
  shellIntegrationActive: boolean;
}

/** Pure rolling line buffer safe to unit test in Node without VS Code APIs. */
export class TerminalOutputRing {
  private readonly maxLines: number;
  private readonly maxChars: number;
  private lines: string[] = [];
  private partialLine = "";
  private shellIntegrationActive = false;

  constructor(maxLines: number = 200, maxChars: number = 16_000) {
    this.maxLines = Math.max(1, maxLines);
    this.maxChars = Math.max(256, maxChars);
  }

  public markShellIntegrationActive(): void {
    this.shellIntegrationActive = true;
  }

  public appendChunk(raw: string): void {
    const cleaned = raw.replace(ANSI_ESCAPE_RE, "").replace(/\r\n/g, "\n").replace(/\r/g, "\n");
    if (!cleaned) return;
    const parts = (this.partialLine + cleaned).split("\n");
    this.partialLine = parts.pop() ?? "";
    if (parts.length > 0) {
      this.lines.push(...parts);
      if (this.lines.length > this.maxLines * 2) {
        this.lines = this.lines.slice(this.lines.length - this.maxLines * 2);
      }
    }
  }

  public finishCommand(): void {
    if (this.partialLine.length > 0) {
      this.lines.push(this.partialLine);
      this.partialLine = "";
    }
    while (this.lines.length > 0 && this.lines[this.lines.length - 1]!.trim().length === 0) {
      this.lines.pop();
    }
    if (this.lines.length > this.maxLines) {
      this.lines = this.lines.slice(this.lines.length - this.maxLines);
    }
  }

  public appendCommandHeader(commandLine: string | undefined): void {
    const trimmed = commandLine?.trim();
    if (!trimmed) return;
    this.finishCommand();
    this.lines.push(`$ ${trimmed}`);
    if (this.lines.length > this.maxLines) {
      this.lines = this.lines.slice(this.lines.length - this.maxLines);
    }
  }

  public readRecent(
    maxLines: number = this.maxLines,
    maxChars: number = this.maxChars,
  ): TerminalRecentSnapshot {
    const combined = this.partialLine.length > 0 ? [...this.lines, this.partialLine] : this.lines;
    let end = combined.length;
    while (end > 0 && combined[end - 1]!.trim().length === 0) {
      end -= 1;
    }
    if (end === 0) {
      return {
        text: "",
        lineCount: 0,
        shellIntegrationActive: this.shellIntegrationActive,
      };
    }
    const safeLines = Math.max(1, Math.min(this.maxLines, Math.floor(maxLines)));
    const slice = combined.slice(Math.max(0, end - safeLines), end);
    let text = slice.join("\n");
    let lineCount = slice.length;
    if (text.length > maxChars) {
      const marker = "[... earlier lines truncated ...]\n";
      const budget = Math.max(0, maxChars - marker.length);
      text = marker + text.slice(text.length - budget);
      lineCount = text.split("\n").length;
    }
    return {
      text,
      lineCount,
      shellIntegrationActive: this.shellIntegrationActive,
    };
  }
}

interface ShellExecutionEventLike {
  execution?: {
    commandLine?: { value?: string };
    read?: () => AsyncIterable<string>;
  };
}

interface VsCodeWindowWithShellIntegration {
  onDidStartTerminalShellExecution?: (
    listener: (e: ShellExecutionEventLike) => void,
  ) => vscode.Disposable;
}

/** Subscribes to VS Code shell-integration execution events and captures rolling output. */
export function attachTerminalCapture(
  context: vscode.ExtensionContext,
  vscodeWindow: unknown,
): TerminalOutputRing {
  const ring = new TerminalOutputRing(200, 16_000);
  const win = vscodeWindow as VsCodeWindowWithShellIntegration | undefined;
  if (!win || typeof win.onDidStartTerminalShellExecution !== "function") {
    return ring;
  }
  const sub = win.onDidStartTerminalShellExecution((event) => {
    ring.markShellIntegrationActive();
    const execution = event?.execution;
    if (!execution || typeof execution.read !== "function") {
      return;
    }
    ring.appendCommandHeader(execution.commandLine?.value);
    const stream = execution.read();
    void (async () => {
      try {
        for await (const chunk of stream) {
          if (typeof chunk === "string") {
            ring.appendChunk(chunk);
          }
        }
      } catch {
        // Terminal closed or execution cancelled mid-stream.
      } finally {
        ring.finishCommand();
      }
    })();
  });
  context.subscriptions.push(sub);
  return ring;
}
