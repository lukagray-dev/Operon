/**
 * VS Code extension entry point for Operon.
 *
 * Registers the Activity Bar Webview sidebar (`operon.sidebar`) and the
 * `operon.open` panel command, serving the shared `apps/ui/` static bundle,
 * forwarding JSON-RPC 2.0 requests to `operon --stdio`, pumping unsolicited
 * notifications (`storage.changed`, `session.event`), and handling VS Code
 * host shell capabilities (`shell.{open_settings,open_external,open_in,pick_directory}`).
 */

import { spawn } from "node:child_process";
import { existsSync, readFileSync, statSync } from "node:fs";
import { homedir } from "node:os";
import { dirname, resolve } from "node:path";
import * as vscode from "vscode";
import { DaemonClient, resolveDaemonBinary } from "./daemonClient";
import { FileViewer } from "./fileViewer";
import { attachTerminalCapture, type TerminalOutputRing } from "./terminalBuffer";

// Sidebar and standalone webviews share one content provider per extension host.
let fileViewer: FileViewer;
import { renderWebviewHtml, type RenderWebviewHtmlOptions } from "./webviewHtml";

/** Resolves the static UI folder (`ui/` packaged in extension, or monorepo `../ui/dist`). */
function resolveUiRoot(extensionPath: string): string {
  const packaged = resolve(extensionPath, "ui");
  if (existsSync(resolve(packaged, "index.html"))) {
    return packaged;
  }
  return resolve(extensionPath, "..", "ui", "dist");
}

function buildHtmlForWebview(
  webview: vscode.Webview,
  extensionPath: string,
  options?: RenderWebviewHtmlOptions,
): string {
  const uiRoot = resolveUiRoot(extensionPath);
  const indexPath = resolve(uiRoot, "index.html");

  if (!existsSync(indexPath)) {
    return `<!DOCTYPE html><html><body style="background:#000;color:#fff;font-family:sans-serif;padding:16px;">
      <h3>Operon UI bundle missing</h3>
      <p>Run <code>node scripts/build/build-all.mjs</code> from the repository root first.</p>
    </body></html>`;
  }

  const rawHtml = readFileSync(indexPath, "utf8");
  return renderWebviewHtml(
    rawHtml,
    webview.cspSource,
    (relPath) => {
      const targetUri = vscode.Uri.file(resolve(uiRoot, relPath));
      return webview.asWebviewUri(targetUri).toString();
    },
    options,
  );
}

function validateHttpsExternalUrl(rawUrl: string): string {
  const trimmed = rawUrl.trim();
  if (!trimmed.startsWith("https://") || trimmed.length <= "https://".length) {
    throw new Error("only https:// URLs are permitted");
  }
  const hasUnsafe = /[\s"'`&|;<>^%]/.test(trimmed);
  if (hasUnsafe) {
    throw new Error("URL contains disallowed characters");
  }
  return trimmed;
}

function expandTildePath(rawPath: string): string {
  const trimmed = rawPath.trim();
  if (trimmed === "~") {
    return homedir();
  }
  if (trimmed.startsWith("~/") || trimmed.startsWith("~\\")) {
    return resolve(homedir(), trimmed.slice(2));
  }
  return trimmed;
}

async function handleShellOpenIn(target: string, rawPath: string): Promise<void> {
  const resolvedPath = expandTildePath(rawPath);
  if (!resolvedPath || !existsSync(resolvedPath)) {
    throw new Error(`path does not exist: ${resolvedPath}`);
  }

  switch (target) {
    case "vscode": {
      await vscode.commands.executeCommand("vscode.openFolder", vscode.Uri.file(resolvedPath), {
        forceNewWindow: true,
      });
      return;
    }
    case "explorer": {
      await vscode.commands.executeCommand("revealFileInOS", vscode.Uri.file(resolvedPath));
      return;
    }
    case "terminal": {
      const cwd = statSync(resolvedPath).isFile() ? dirname(resolvedPath) : resolvedPath;
      const term = vscode.window.createTerminal({ name: "Operon", cwd });
      term.show();
      return;
    }
    case "antigravity": {
      const child = spawn("antigravity", [resolvedPath], {
        detached: true,
        stdio: "ignore",
        shell: process.platform === "win32",
      });
      child.unref();
      return;
    }
    default:
      throw new Error(`unsupported open_in target: ${target}`);
  }
}

let activeSettingsPanel: vscode.WebviewPanel | undefined;
let terminalRingRef: TerminalOutputRing | undefined;
let hostRpcSeq = 1;

/** Normalizes Windows drive letters (`d:\repo` -> `D:\repo`) to match Rust canonical paths. */
function normalizeWorkspaceFsPath(rawPath: string): string {
  const trimmed = rawPath.trim();
  if (process.platform === "win32" && /^[a-z]:/.test(trimmed)) {
    return `${trimmed[0].toUpperCase()}${trimmed.slice(1)}`;
  }
  return trimmed;
}

/**
 * Resolves the currently open VS Code project folder, or `null` if no folder is open.
 * In multi-root workspaces, prefers the active editor's folder and falls back to the first folder.
 */
function resolveActiveVsCodeWorkspaceDir(): string | null {
  const folders = vscode.workspace.workspaceFolders;
  if (!folders || folders.length === 0) {
    return null;
  }
  if (folders.length > 1) {
    const activeUri = vscode.window.activeTextEditor?.document.uri;
    if (activeUri) {
      const ownerFolder = vscode.workspace.getWorkspaceFolder(activeUri);
      if (ownerFolder) {
        return normalizeWorkspaceFsPath(ownerFolder.uri.fsPath);
      }
    }
  }
  return normalizeWorkspaceFsPath(folders[0].uri.fsPath);
}

/**
 * Automatically registers all currently open VS Code workspace folders in
 * `~/.operon/config/permissions.json -> allowed_directories` so Work tools work out-of-the-box.
 */
async function syncVsCodeAllowedDirectories(daemon: DaemonClient): Promise<void> {
  const folders = vscode.workspace.workspaceFolders;
  if (!folders || folders.length === 0) {
    return;
  }
  for (const folder of folders) {
    const workspaceDir = normalizeWorkspaceFsPath(folder.uri.fsPath);
    if (!workspaceDir) {
      continue;
    }
    try {
      await daemon.sendRaw(
        JSON.stringify({
          jsonrpc: "2.0",
          id: `host-allow-${hostRpcSeq++}`,
          method: "workspace.allow_directory",
          params: { workspace_dir: workspaceDir },
        }),
      );
    } catch (err) {
      console.warn("[Operon VS Code] Failed to auto-allow workspace directory:", err);
    }
  }
}

function openOrRevealSettingsPanel(
  extensionPath: string,
  daemon: DaemonClient,
  initialTab?: string,
): void {
  if (activeSettingsPanel) {
    activeSettingsPanel.reveal(vscode.ViewColumn.Active);
    return;
  }

  const uiRoot = resolveUiRoot(extensionPath);
  const panel = vscode.window.createWebviewPanel(
    "operon.settings",
    "Operon Settings",
    vscode.ViewColumn.Active,
    {
      enableScripts: true,
      retainContextWhenHidden: true,
      localResourceRoots: [vscode.Uri.file(uiRoot)],
    },
  );
  activeSettingsPanel = panel;
  panel.webview.html = buildHtmlForWebview(panel.webview, extensionPath, {
    view: "settings",
    initialTab,
  });

  const bridgeSub = attachRpcBridge(panel.webview, daemon, extensionPath, terminalRingRef);
  panel.onDidDispose(() => {
    bridgeSub.dispose();
    if (activeSettingsPanel === panel) {
      activeSettingsPanel = undefined;
    }
  });
}

function attachRpcBridge(
  webview: vscode.Webview,
  daemon: DaemonClient,
  extensionPath: string,
  terminalRing?: TerminalOutputRing,
): vscode.Disposable {
  const unsubNotif = daemon.onNotification((rawNotification) => {
    void webview.postMessage({
      type: "operon.rpc.notification",
      payload: rawNotification,
    });
  });

  const msgSub = webview.onDidReceiveMessage(async (message: unknown) => {
    const msg = message as { type?: string; payload?: string } | undefined;
    if (!msg || msg.type !== "operon.rpc" || typeof msg.payload !== "string") {
      return;
    }

    let parsedRequest: {
      id?: number | string | null;
      method?: string;
      params?: Record<string, unknown>;
    } = {};
    try {
      parsedRequest = JSON.parse(msg.payload) as typeof parsedRequest;
    } catch {
      // Forward malformed JSON to daemon so canonical -32700 error handling runs.
    }

    const replyOk = async (result: unknown) => {
      await webview.postMessage({
        type: "operon.rpc.reply",
        payload: JSON.stringify({
          jsonrpc: "2.0",
          id: parsedRequest.id ?? null,
          result,
        }),
      });
    };

    const replyErr = async (code: number, errMsg: string) => {
      await webview.postMessage({
        type: "operon.rpc.reply",
        payload: JSON.stringify({
          jsonrpc: "2.0",
          id: parsedRequest.id ?? null,
          error: { code, message: errMsg },
        }),
      });
    };

    if (parsedRequest.method === "shell.open_file" || parsedRequest.method === "shell.open_diff") {
      try {
        await fileViewer.open(parsedRequest.method, parsedRequest.params ?? {});
        await replyOk({ ok: true });
      } catch (error) {
        await replyErr(-32603, error instanceof Error ? error.message : String(error));
      }
      return;
    }

    // Intercept `shell.open_settings` in the extension host to launch an editor-area WebviewPanel tab.
    if (parsedRequest.method === "shell.open_settings") {
      const tab =
        typeof parsedRequest.params?.tab === "string" ? parsedRequest.params.tab : undefined;
      openOrRevealSettingsPanel(extensionPath, daemon, tab);
      await replyOk({ opened_in_tab: true });
      return;
    }

    // Intercept `shell.pick_directory` to open the native OS folder dialog via VS Code's host API.
    if (parsedRequest.method === "shell.pick_directory") {
      const title =
        typeof parsedRequest.params?.title === "string" && parsedRequest.params.title.trim()
          ? parsedRequest.params.title.trim()
          : "Select Folder";
      const defaultPathRaw =
        typeof parsedRequest.params?.default_path === "string"
          ? parsedRequest.params.default_path.trim()
          : "";
      const defaultUri =
        defaultPathRaw && !defaultPathRaw.startsWith("~")
          ? vscode.Uri.file(defaultPathRaw)
          : undefined;
      const picked = await vscode.window.showOpenDialog({
        canSelectFiles: false,
        canSelectFolders: true,
        canSelectMany: false,
        openLabel: "Select Folder",
        title,
        ...(defaultUri ? { defaultUri } : {}),
      });
      await replyOk({
        supported: true,
        path: picked?.[0]?.fsPath ?? null,
      });
      return;
    }

    if (parsedRequest.method === "shell.open_browser") {
      try {
        const href = parsedRequest.params?.url;
        if (typeof href !== "string") throw new Error("Expected a URL");
        const url = new URL(href);
        if (!["http:", "https:"].includes(url.protocol) || url.username || url.password) {
          throw new Error("Expected an HTTP or HTTPS URL without credentials");
        }
        await vscode.commands.executeCommand("simpleBrowser.show", url.href);
        await replyOk({ ok: true });
      } catch (error) {
        await replyErr(-32603, error instanceof Error ? error.message : String(error));
      }
      return;
    }

    if (parsedRequest.method === "shell.open_external") {
      try {
        const url = validateHttpsExternalUrl(
          typeof parsedRequest.params?.url === "string" ? parsedRequest.params.url : "",
        );
        await vscode.env.openExternal(vscode.Uri.parse(url));
        await replyOk({ ok: true });
      } catch (err) {
        await replyErr(-32602, err instanceof Error ? err.message : String(err));
      }
      return;
    }

    if (parsedRequest.method === "shell.open_in") {
      try {
        const target =
          typeof parsedRequest.params?.target === "string" ? parsedRequest.params.target : "";
        const targetPath =
          typeof parsedRequest.params?.path === "string" ? parsedRequest.params.path : "";
        await handleShellOpenIn(target, targetPath);
        await replyOk({ ok: true });
      } catch (err) {
        await replyErr(-32602, err instanceof Error ? err.message : String(err));
      }
      return;
    }

    if (parsedRequest.method === "shell.notify") {
      const title =
        typeof parsedRequest.params?.title === "string" ? parsedRequest.params.title.trim() : "";
      const body =
        typeof parsedRequest.params?.body === "string" ? parsedRequest.params.body.trim() : "";
      const message = title && body ? `${title}: ${body}` : title || body;
      if (message) {
        void vscode.window.showInformationMessage(message);
      }
      await replyOk({ ok: true });
      return;
    }

    if (parsedRequest.method === "terminal.read_recent") {
      const maxLines =
        typeof parsedRequest.params?.max_lines === "number"
          ? Math.max(1, Math.min(200, Math.floor(parsedRequest.params.max_lines)))
          : 200;
      const snap = terminalRing
        ? terminalRing.readRecent(maxLines, 16_000)
        : { text: "", lineCount: 0, shellIntegrationActive: false };
      await replyOk(snap);
      return;
    }

    try {
      const reply = await daemon.sendRaw(msg.payload);
      await webview.postMessage({ type: "operon.rpc.reply", payload: reply });
    } catch (err) {
      await replyErr(-32603, err instanceof Error ? err.message : "Daemon communication failed");
    }
  });

  return vscode.Disposable.from(msgSub, new vscode.Disposable(unsubNotif));
}

class OperonSidebarProvider implements vscode.WebviewViewProvider {
  private activeView: vscode.WebviewView | undefined;

  constructor(
    private readonly extensionPath: string,
    private readonly daemon: DaemonClient,
    private readonly onRegisterWorkspaceWebview: (webview: vscode.Webview) => vscode.Disposable,
  ) {}

  public postNewConversation(): void {
    void this.activeView?.webview.postMessage({
      type: "operon.host.new_conversation",
      workspaceDir: resolveActiveVsCodeWorkspaceDir(),
    });
  }

  resolveWebviewView(webviewView: vscode.WebviewView): void {
    this.activeView = webviewView;
    const uiRoot = resolveUiRoot(this.extensionPath);
    webviewView.webview.options = {
      enableScripts: true,
      localResourceRoots: [vscode.Uri.file(uiRoot)],
    };

    webviewView.webview.html = buildHtmlForWebview(webviewView.webview, this.extensionPath, {
      workspaceDir: resolveActiveVsCodeWorkspaceDir(),
    });
    const bridgeSub = attachRpcBridge(
      webviewView.webview,
      this.daemon,
      this.extensionPath,
      terminalRingRef,
    );
    const wsRegSub = this.onRegisterWorkspaceWebview(webviewView.webview);
    webviewView.onDidDispose(() => {
      if (this.activeView === webviewView) {
        this.activeView = undefined;
      }
      wsRegSub.dispose();
      bridgeSub.dispose();
    });
  }
}

export function activate(context: vscode.ExtensionContext): void {
  const daemonBin = resolveDaemonBinary(context.extensionPath);
  const daemon = new DaemonClient(daemonBin);
  fileViewer = new FileViewer(vscode, daemon);
  context.subscriptions.push(daemon, fileViewer);

  const activeWorkspaceWebviews = new Set<vscode.Webview>();
  const registerWorkspaceWebview = (webview: vscode.Webview): vscode.Disposable => {
    activeWorkspaceWebviews.add(webview);
    return new vscode.Disposable(() => {
      activeWorkspaceWebviews.delete(webview);
    });
  };
  const broadcastWorkspaceContext = (): void => {
    const workspaceDir = resolveActiveVsCodeWorkspaceDir();
    for (const webview of activeWorkspaceWebviews) {
      void webview.postMessage({
        type: "operon.host.workspace_context",
        workspaceDir,
      });
    }
  };

  terminalRingRef = attachTerminalCapture(context, vscode.window);
  void syncVsCodeAllowedDirectories(daemon);

  // Execute daemon-initiated `host.rpc` requests forwarded from connected Mobile peers.
  daemon.onReverseRequest(async (method, params) => {
    try {
      if (method === "shell.open_file" || method === "shell.open_diff") {
        await fileViewer.open(method, params);
        return { result: { ok: true } };
      }
      if (method === "shell.open_browser") {
        const href = params.url;
        if (typeof href !== "string") throw new Error("Expected a URL");
        const url = new URL(href);
        if (!["http:", "https:"].includes(url.protocol) || url.username || url.password) {
          throw new Error("Expected an HTTP or HTTPS URL without credentials");
        }
        await vscode.commands.executeCommand("simpleBrowser.show", url.href);
        return { result: { ok: true } };
      }
      if (method === "shell.open_external") {
        const url = validateHttpsExternalUrl(typeof params.url === "string" ? params.url : "");
        await vscode.env.openExternal(vscode.Uri.parse(url));
        return { result: { ok: true } };
      }
      if (method === "shell.open_in") {
        const target = typeof params.target === "string" ? params.target : "";
        const targetPath = typeof params.path === "string" ? params.path : "";
        await handleShellOpenIn(target, targetPath);
        return { result: { ok: true } };
      }
      if (method === "shell.notify") {
        const title = typeof params.title === "string" ? params.title.trim() : "";
        const body = typeof params.body === "string" ? params.body.trim() : "";
        const message = title && body ? `${title}: ${body}` : title || body;
        if (message) void vscode.window.showInformationMessage(message);
        return { result: { ok: true } };
      }
      if (method === "terminal.read_recent") {
        const maxLines =
          typeof params.max_lines === "number"
            ? Math.max(1, Math.min(200, Math.floor(params.max_lines)))
            : 200;
        const snap = terminalRingRef
          ? terminalRingRef.readRecent(maxLines, 16_000)
          : { text: "", lineCount: 0, shellIntegrationActive: false };
        return { result: snap };
      }
      return { error: { code: -32601, message: `Unsupported VS Code host.rpc method: ${method}` } };
    } catch (err) {
      return {
        error: { code: -32603, message: err instanceof Error ? err.message : String(err) },
      };
    }
  });

  context.subscriptions.push(
    vscode.workspace.onDidChangeWorkspaceFolders(() => {
      void syncVsCodeAllowedDirectories(daemon);
      broadcastWorkspaceContext();
    }),
  );

  context.subscriptions.push(
    vscode.window.onDidChangeActiveTextEditor(() => {
      if ((vscode.workspace.workspaceFolders?.length ?? 0) > 1) {
        broadcastWorkspaceContext();
      }
    }),
  );

  const sidebarProvider = new OperonSidebarProvider(
    context.extensionPath,
    daemon,
    registerWorkspaceWebview,
  );

  context.subscriptions.push(
    vscode.window.registerWebviewViewProvider("operon.sidebar", sidebarProvider, {
      webviewOptions: { retainContextWhenHidden: true },
    }),
  );

  context.subscriptions.push(
    vscode.commands.registerCommand("operon.newConversation", async () => {
      await vscode.commands.executeCommand("operon.sidebar.focus");
      sidebarProvider.postNewConversation();
    }),
  );

  context.subscriptions.push(
    vscode.commands.registerCommand("operon.openSettings", () => {
      openOrRevealSettingsPanel(context.extensionPath, daemon);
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

      panel.webview.html = buildHtmlForWebview(panel.webview, context.extensionPath, {
        workspaceDir: resolveActiveVsCodeWorkspaceDir(),
      });
      const bridgeSub = attachRpcBridge(
        panel.webview,
        daemon,
        context.extensionPath,
        terminalRingRef,
      );
      const wsRegSub = registerWorkspaceWebview(panel.webview);
      panel.onDidDispose(() => {
        wsRegSub.dispose();
        bridgeSub.dispose();
      });
    }),
  );
}

export function deactivate(): void {
  // Child daemon cleanup runs via context.subscriptions (DaemonClient.dispose).
}
