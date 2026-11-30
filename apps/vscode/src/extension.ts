/**
 * VS Code extension entry point for Operon.
 *
 * Registers the Activity Bar Webview sidebar (`operon.sidebar`) and the
 * `operon.open` panel command, serving the shared `ui/` static bundle and
 * forwarding JSON-RPC 2.0 messages to the local `operon` Rust daemon.
 */

import { existsSync, readFileSync } from "node:fs";
import { resolve } from "node:path";
import * as vscode from "vscode";
import { DaemonClient, resolveDaemonBinary } from "./daemonClient";
import { renderWebviewHtml } from "./webviewHtml";

/** Resolves the static UI folder (`ui/` packaged in extension, or monorepo `../../ui/dist`). */
function resolveUiRoot(extensionPath: string): string {
  const packaged = resolve(extensionPath, "ui");
  if (existsSync(resolve(packaged, "index.html"))) {
    return packaged;
  }
  return resolve(extensionPath, "..", "..", "ui", "dist");
}

function buildHtmlForWebview(
  webview: vscode.Webview,
  extensionPath: string,
): string {
  const uiRoot = resolveUiRoot(extensionPath);
  const indexPath = resolve(uiRoot, "index.html");

  if (!existsSync(indexPath)) {
    return `<!DOCTYPE html><html><body style="background:#000;color:#fff;font-family:sans-serif;padding:16px;">
      <h3>Operon UI bundle missing</h3>
      <p>Run <code>node scripts/build-all.mjs</code> from the repository root first.</p>
    </body></html>`;
  }

  const rawHtml = readFileSync(indexPath, "utf8");
  return renderWebviewHtml(rawHtml, webview.cspSource, (relPath) => {
    const targetUri = vscode.Uri.file(resolve(uiRoot, relPath));
    return webview.asWebviewUri(targetUri).toString();
  });
}

function attachRpcBridge(
  webview: vscode.Webview,
  daemon: DaemonClient,
): vscode.Disposable {
  return webview.onDidReceiveMessage(async (message: unknown) => {
    const msg = message as { type?: string; payload?: string } | undefined;
    if (!msg || msg.type !== "operon.rpc" || typeof msg.payload !== "string") {
      return;
    }

    try {
      const reply = await daemon.sendRaw(msg.payload);
      await webview.postMessage({ type: "operon.rpc.reply", payload: reply });
    } catch (err) {
      let id: number | string | null = null;
      try {
        const parsed = JSON.parse(msg.payload) as { id?: number | string | null };
        id = parsed.id ?? null;
      } catch {
        // Keep null id if incoming payload was invalid JSON.
      }

      const errorReply = JSON.stringify({
        jsonrpc: "2.0",
        id,
        error: {
          code: -32603,
          message: err instanceof Error ? err.message : "Daemon communication failed",
        },
      });
      await webview.postMessage({ type: "operon.rpc.reply", payload: errorReply });
    }
  });
}

class OperonSidebarProvider implements vscode.WebviewViewProvider {
  constructor(
    private readonly extensionPath: string,
    private readonly daemon: DaemonClient,
  ) {}

  resolveWebviewView(webviewView: vscode.WebviewView): void {
    const uiRoot = resolveUiRoot(this.extensionPath);
    webviewView.webview.options = {
      enableScripts: true,
      localResourceRoots: [vscode.Uri.file(uiRoot)],
    };

    webviewView.webview.html = buildHtmlForWebview(
      webviewView.webview,
      this.extensionPath,
    );
    attachRpcBridge(webviewView.webview, this.daemon);
  }
}

export function activate(context: vscode.ExtensionContext): void {
  const daemonBin = resolveDaemonBinary(context.extensionPath);
  const daemon = new DaemonClient(daemonBin);
  context.subscriptions.push(daemon);

  const sidebarProvider = new OperonSidebarProvider(
    context.extensionPath,
    daemon,
  );

  context.subscriptions.push(
    vscode.window.registerWebviewViewProvider("operon.sidebar", sidebarProvider, {
      webviewOptions: { retainContextWhenHidden: true },
    }),
  );

  context.subscriptions.push(
    vscode.commands.registerCommand("operon.open", () => {
      const uiRoot = resolveUiRoot(context.extensionPath);
      const panel = vscode.window.createWebviewPanel(
        "operon.panel",
        "Operon",
        vscode.ViewColumn.Beside,
        {
          enableScripts: true,
          retainContextWhenHidden: true,
          localResourceRoots: [vscode.Uri.file(uiRoot)],
        },
      );

      panel.webview.html = buildHtmlForWebview(
        panel.webview,
        context.extensionPath,
      );
      const bridgeSub = attachRpcBridge(panel.webview, daemon);
      panel.onDidDispose(() => bridgeSub.dispose());
    }),
  );
}

export function deactivate(): void {
  // Child daemon cleanup runs via context.subscriptions (DaemonClient.dispose).
}
