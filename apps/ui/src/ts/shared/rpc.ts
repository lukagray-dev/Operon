/**
 * Unified JSON-RPC 2.0 client transport layer.
 *
 * All four Operon surfaces speak the exact same JSON-RPC 2.0 strings over three concrete bridges:
 * - Tauri (Desktop & Mobile): `window.__TAURI_INTERNALS__.invoke("rpc_call", { payload })`
 * - VS Code: `vscode.postMessage({ type: "operon.rpc", payload })`
 * - Chrome MV3: `chrome.runtime.sendMessage({ type: "operon.rpc.v2", payload })`
 * - Mock Preview (`?mock=1`): in-memory `createMockTransport(host)` for UI development
 */

import { createMockTransport } from "./mockTransport.js";
import type { HostKind, JsonRpcNotification, JsonRpcRequest, JsonRpcResponse } from "./types.js";

/** Raw string-in / string-out RPC transport implemented by each host bridge. */
export interface RawRpcTransport {
  readonly label: string;
  sendRaw(payload: string): Promise<string>;
  /** Subscribe to unsolicited JSON-RPC 2.0 notifications (`session.event`, `storage.changed`). */
  onNotification?(handler: (rawNotification: string) => void): () => void;
}

type NotificationCallback = (params: unknown) => void;

/**
 * Typed JSON-RPC 2.0 client wrapping a `RawRpcTransport`.
 * Handles both correlated request/response calls and push notification fan-out.
 */
export class RpcClient {
  private nextId = 1;
  private readonly transport: RawRpcTransport;
  private readonly listeners = new Map<string, Set<NotificationCallback>>();
  private transportUnsubscribe: (() => void) | null = null;

  constructor(transport: RawRpcTransport) {
    this.transport = transport;
  }

  get transportLabel(): string {
    return this.transport.label;
  }

  /** Sends a JSON-RPC 2.0 request and resolves its typed `result` or throws on RPC error. */
  async call<TResult>(method: string, params: Record<string, unknown> = {}): Promise<TResult> {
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

  /**
   * Registers a typed listener for unsolicited JSON-RPC 2.0 notifications
   * (for example `session.event` or `storage.changed`).
   * Returns an unsubscribe callback so UI modules can clean up cleanly.
   */
  onNotification<TParams>(method: string, handler: (params: TParams) => void): () => void {
    this.ensureTransportSubscribed();

    let bucket = this.listeners.get(method);
    if (!bucket) {
      bucket = new Set();
      this.listeners.set(method, bucket);
    }

    const wrapped: NotificationCallback = (params) => {
      handler(params as TParams);
    };
    bucket.add(wrapped);

    return () => {
      const current = this.listeners.get(method);
      if (!current) {
        return;
      }
      current.delete(wrapped);
      if (current.size === 0) {
        this.listeners.delete(method);
      }
      // Tear down the underlying bridge subscription once no listeners remain.
      if (this.listeners.size === 0 && this.transportUnsubscribe) {
        this.transportUnsubscribe();
        this.transportUnsubscribe = null;
      }
    };
  }

  private ensureTransportSubscribed(): void {
    if (this.transportUnsubscribe || !this.transport.onNotification) {
      return;
    }

    this.transportUnsubscribe = this.transport.onNotification((rawNotification) => {
      this.dispatchNotification(rawNotification);
    });
  }

  private dispatchNotification(rawNotification: string): void {
    let parsed: Partial<JsonRpcNotification<unknown>> & { id?: unknown };
    try {
      parsed = JSON.parse(rawNotification) as Partial<JsonRpcNotification<unknown>> & {
        id?: unknown;
      };
    } catch {
      // Ignore non-JSON noise coming from host channels.
      return;
    }

    // Notifications must have a method and must NOT carry a request id.
    if (
      parsed.jsonrpc !== "2.0" ||
      typeof parsed.method !== "string" ||
      (parsed.id !== undefined && parsed.id !== null)
    ) {
      return;
    }

    const bucket = this.listeners.get(parsed.method);
    if (!bucket) {
      return;
    }

    for (const listener of bucket) {
      listener(parsed.params);
    }
  }
}

interface TauriInternals {
  invoke<T = unknown>(cmd: string, args?: Record<string, unknown>): Promise<T>;
}

interface TauriEventApi {
  listen<T = unknown>(
    event: string,
    handler: (event: { event: string; payload: T }) => void,
  ): Promise<() => void>;
}

interface VsCodeApi {
  postMessage(message: unknown): void;
}

interface ChromeRuntime {
  sendMessage(message: unknown): Promise<{ ok: boolean; payload?: string; error?: string }>;
  onMessage?: {
    addListener(
      listener: (
        message: { type?: string; payload?: string },
        sender: unknown,
        sendResponse: unknown,
      ) => void,
    ): void;
    removeListener(
      listener: (
        message: { type?: string; payload?: string },
        sender: unknown,
        sendResponse: unknown,
      ) => void,
    ): void;
  };
}

/**
 * Creates a Tauri IPC bridge that calls `rpc_call` in `src-tauri` and forwards
 * unsolicited `operon:rpc` Tauri events to notification subscribers.
 */
function createTauriTransport(tauri: TauriInternals): RawRpcTransport {
  return {
    label: "Tauri IPC",
    async sendRaw(payload: string): Promise<string> {
      return tauri.invoke<string>("rpc_call", { payload });
    },
    onNotification(handler: (rawNotification: string) => void): () => void {
      const win = globalThis as {
        __TAURI__?: { event?: TauriEventApi };
      };
      const eventApi = win.__TAURI__?.event;
      if (!eventApi) {
        return () => {};
      }

      let disposed = false;
      let unlisten: (() => void) | null = null;
      void eventApi
        .listen<string>("operon:rpc", (evt) => {
          if (!disposed && typeof evt.payload === "string") {
            handler(evt.payload);
          }
        })
        .then((fn) => {
          if (disposed) {
            fn();
          } else {
            unlisten = fn;
          }
        })
        .catch(() => {
          // Ignore event subscription errors when host omits event plugin permissions.
        });

      return () => {
        disposed = true;
        if (unlisten) {
          unlisten();
          unlisten = null;
        }
      };
    },
  };
}

/**
 * Creates a VS Code Webview bridge correlating `postMessage` replies by JSON-RPC `id`
 * and forwarding unsolicited notifications to subscribers.
 */
function createVsCodeTransport(vscode: VsCodeApi): RawRpcTransport {
  const pending = new Map<
    number | string,
    { resolve: (raw: string) => void; reject: (err: Error) => void }
  >();
  const notificationHandlers = new Set<(rawNotification: string) => void>();

  if (typeof window !== "undefined") {
    window.addEventListener("message", (event: MessageEvent) => {
      const data = event.data as { type?: string; payload?: string } | undefined;
      if (!data || typeof data.payload !== "string") {
        return;
      }

      if (data.type === "operon.rpc.notification") {
        for (const handler of notificationHandlers) {
          handler(data.payload);
        }
        return;
      }

      if (data.type !== "operon.rpc.reply") {
        return;
      }

      try {
        const parsed = JSON.parse(data.payload) as { id?: number | string | null };
        if (parsed.id !== undefined && parsed.id !== null && pending.has(parsed.id)) {
          const entry = pending.get(parsed.id);
          pending.delete(parsed.id);
          entry?.resolve(data.payload);
        } else if (parsed.id === undefined || parsed.id === null) {
          for (const handler of notificationHandlers) {
            handler(data.payload);
          }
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
          reject(new Error("VS Code RPC bridge timed out after 120s"));
        }, 120_000);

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
    onNotification(handler: (rawNotification: string) => void): () => void {
      notificationHandlers.add(handler);
      return () => {
        notificationHandlers.delete(handler);
      };
    },
  };
}

/** Creates a Chrome MV3 bridge sending RPC payloads through the persistent service worker port. */
function createChromeTransport(runtime: ChromeRuntime): RawRpcTransport {
  return {
    label: "Chrome Side Panel -> Native Messaging",
    async sendRaw(payload: string): Promise<string> {
      const reloadMessage = "Reload Operon in Extensions and reopen its side panel.";
      let reply: Awaited<ReturnType<ChromeRuntime["sendMessage"]>>;
      try {
        reply = await runtime.sendMessage({ type: "operon.rpc.v2", payload });
      } catch (err) {
        const message = err instanceof Error ? err.message : String(err);
        throw new Error(`Chrome extension worker did not reply: ${message}. ${reloadMessage}`);
      }
      if (!reply || !reply.ok || typeof reply.payload !== "string") {
        throw new Error(reply?.error ?? reloadMessage);
      }
      return reply.payload;
    },
    onNotification(handler: (rawNotification: string) => void): () => void {
      if (!runtime.onMessage) {
        return () => {};
      }
      const listener = (message: { type?: string; payload?: string }) => {
        if (
          message &&
          message.type === "operon.rpc.notification" &&
          typeof message.payload === "string"
        ) {
          handler(message.payload);
        }
      };
      runtime.onMessage.addListener(listener);
      return () => {
        runtime.onMessage?.removeListener(listener);
      };
    },
  };
}

/**
 * Selects the matching transport bridge for the detected host.
 * When `?mock=1` is present in the URL query string, returns the stateful in-memory
 * `createMockTransport(host)` so the shared UI can be previewed cleanly without a native shell.
 * Otherwise, throws explicitly if opened outside a host shell so real integration errors surface loudly.
 */
export function createHostTransport(host: HostKind): RawRpcTransport {
  const search = typeof location !== "undefined" ? location.search : "";
  if (search && new URLSearchParams(search).get("mock") === "1") {
    return createMockTransport(host);
  }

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
          `No native bridge found for host "${host}". Open inside Tauri, VS Code, or Chrome (or pass ?mock=1).`,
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

/**
 * Overrides or clears the shared `RpcClient` instance for automated Node unit tests.
 * Never call this from production UI code.
 */
export function resetRpcForTests(client: RpcClient | null = null): void {
  sharedClient = client;
}
