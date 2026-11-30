/**
 * Unified JSON-RPC 2.0 client transport layer.
 *
 * All four Operon surfaces speak the exact same JSON-RPC 2.0 strings over three concrete bridges:
 * - Tauri (Desktop & Mobile): `window.__TAURI_INTERNALS__.invoke("rpc_call", { payload })`
 * - VS Code: `vscode.postMessage({ type: "operon.rpc", payload })`
 * - Chrome MV3: `chrome.runtime.sendMessage({ type: "operon.rpc", payload })`
 */

import type { HostKind, JsonRpcRequest, JsonRpcResponse } from "./types.js";

/** Raw string-in / string-out RPC transport implemented by each host bridge. */
export interface RawRpcTransport {
  readonly label: string;
  sendRaw(payload: string): Promise<string>;
}

/** Typed JSON-RPC 2.0 client wrapping a `RawRpcTransport`. */
export class RpcClient {
  private nextId = 1;
  private readonly transport: RawRpcTransport;

  constructor(transport: RawRpcTransport) {
    this.transport = transport;
  }

  get transportLabel(): string {
    return this.transport.label;
  }

  /** Sends a JSON-RPC 2.0 request and resolves its typed `result` or throws on RPC error. */
  async call<TResult>(
    method: string,
    params: Record<string, unknown> = {},
  ): Promise<TResult> {
    const id = this.nextId++;
    const request: JsonRpcRequest = {
      jsonrpc: "2.0",
      id,
      method,
      params,
    };

    const rawReply = await this.transport.sendRaw(JSON.stringify(request));
    const parsed = JSON.parse(rawReply) as JsonRpcResponse<TResult>;

    if (parsed.error) {
      throw new Error(`RPC ${parsed.error.code}: ${parsed.error.message}`);
    }

    if (typeof parsed.result === "undefined") {
      throw new Error(`RPC response for "${method}" omitted result`);
    }

    return parsed.result;
  }
}

interface TauriInternals {
  invoke<T = unknown>(cmd: string, args?: Record<string, unknown>): Promise<T>;
}

interface VsCodeApi {
  postMessage(message: unknown): void;
}

interface ChromeRuntime {
  sendMessage(message: unknown): Promise<{ ok: boolean; payload?: string; error?: string }>;
}

/** Creates a Tauri IPC bridge that calls the `rpc_call` command in `src-tauri`. */
function createTauriTransport(tauri: TauriInternals): RawRpcTransport {
  return {
    label: "Tauri IPC",
    async sendRaw(payload: string): Promise<string> {
      return tauri.invoke<string>("rpc_call", { payload });
    },
  };
}

/**
 * Creates a VS Code Webview bridge correlating `postMessage` replies by JSON-RPC `id`.
 * Timeout ensures failed daemon spawns reject cleanly instead of hanging forever.
 */
function createVsCodeTransport(vscode: VsCodeApi): RawRpcTransport {
  const pending = new Map<
    number | string,
    { resolve: (raw: string) => void; reject: (err: Error) => void }
  >();

  if (typeof window !== "undefined") {
    window.addEventListener("message", (event: MessageEvent) => {
      const data = event.data as { type?: string; payload?: string } | undefined;
      if (!data || data.type !== "operon.rpc.reply" || typeof data.payload !== "string") {
        return;
      }
      try {
        const parsed = JSON.parse(data.payload) as { id?: number | string | null };
        if (parsed.id !== undefined && parsed.id !== null && pending.has(parsed.id)) {
          const entry = pending.get(parsed.id);
          pending.delete(parsed.id);
          entry?.resolve(data.payload);
        }
      } catch {
        // Ignore malformed cross-extension messages not targeting Operon RPC.
      }
    });
  }

  return {
    label: "VS Code Webview -> Stdio Daemon",
    sendRaw(payload: string): Promise<string> {
      const req = JSON.parse(payload) as { id: number };
      return new Promise<string>((resolve, reject) => {
        const timer = setTimeout(() => {
          pending.delete(req.id);
          reject(new Error("VS Code RPC bridge timed out after 10s"));
        }, 10_000);

        pending.set(req.id, {
          resolve: (raw) => {
            clearTimeout(timer);
            resolve(raw);
          },
          reject: (err) => {
            clearTimeout(timer);
            reject(err);
          },
        });

        vscode.postMessage({ type: "operon.rpc", payload });
      });
    },
  };
}

/** Creates a Chrome MV3 bridge sending RPC payloads through the service worker. */
function createChromeTransport(runtime: ChromeRuntime): RawRpcTransport {
  return {
    label: "Chrome Side Panel -> Native Messaging",
    async sendRaw(payload: string): Promise<string> {
      const reply = await runtime.sendMessage({ type: "operon.rpc", payload });
      if (!reply || !reply.ok || typeof reply.payload !== "string") {
        throw new Error(reply?.error ?? "Chrome Native Messaging bridge failed");
      }
      return reply.payload;
    },
  };
}

/**
 * Selects the matching transport bridge for the detected host.
 * Throws explicitly if opened outside a host shell so callers surface a clear error.
 */
export function createHostTransport(host: HostKind): RawRpcTransport {
  const win = globalThis as Record<string, unknown>;

  if (host === "vscode" && typeof win.acquireVsCodeApi === "function") {
    const acquire = win.acquireVsCodeApi as () => VsCodeApi;
    return createVsCodeTransport(acquire());
  }

  if (host === "chrome") {
    const chromeObj = win.chrome as { runtime?: ChromeRuntime } | undefined;
    if (chromeObj?.runtime?.sendMessage) {
      return createChromeTransport(chromeObj.runtime);
    }
  }

  const tauri = win.__TAURI_INTERNALS__ as TauriInternals | undefined;
  if (tauri && typeof tauri.invoke === "function") {
    return createTauriTransport(tauri);
  }

  return {
    label: "Standalone Preview (No Native Host)",
    sendRaw(): Promise<string> {
      return Promise.reject(
        new Error(
          `No native bridge found for host "${host}". Open inside Tauri, VS Code, or Chrome.`,
        ),
      );
    },
  };
}

let sharedClient: RpcClient | null = null;

/**
 * Initializes the single shared `RpcClient` once during `app.ts` boot so all
 * feature `ipc.ts` modules share one host transport and request ID sequence.
 */
export function initRpc(host: HostKind): RpcClient {
  if (!sharedClient) {
    sharedClient = new RpcClient(createHostTransport(host));
  }
  return sharedClient;
}

/** Returns the shared `RpcClient` initialized by `app.ts` (throws if called before boot). */
export function getRpc(): RpcClient {
  if (!sharedClient) {
    throw new Error("RpcClient has not been initialized. Call initRpc(host) at startup.");
  }
  return sharedClient;
}
