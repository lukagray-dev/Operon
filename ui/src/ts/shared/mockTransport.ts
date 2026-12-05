/**
 * Stateful in-memory JSON-RPC 2.0 mock transport (`?mock=1`).
 *
 * Architectural rule (`docs/UI-ARCHITECTURE-AND-MOCKING.md`):
 * All dummy data, simulated desktop window state, and fake push notifications
 * live strictly inside this transport module—never inside feature UI modules.
 * When the real Rust backend (`operon-rs` / `operon-bridge` / Tauri Desktop) handles
 * an RPC method, zero lines of feature UI code need to change.
 */

import type { RawRpcTransport } from "./rpc.js";
import type {
  HostKind,
  JsonRpcRequest,
  JsonRpcResponse,
  SessionCreateParams,
  SessionMode,
  SessionSummary,
} from "./types.js";

/** Diagnostic snapshot exposed via `getMockState()` or `system.*` for inspection/testing. */
export interface MockWindowState {
  isMaximized: boolean;
  isMinimized: boolean;
  isClosed: boolean;
  openedUrls: string[];
}

/**
 * Creates an isolated stateful `RawRpcTransport` for `?mock=1` previews and unit tests.
 * Each invocation gets its own in-memory session manifest and window state so tests
 * never leak state across cases.
 */
export function createMockTransport(host: HostKind): RawRpcTransport {
  const notificationListeners = new Set<(rawNotification: string) => void>();
  let sequenceCounter = 1;

  // Simulated Desktop native window state used by titlebar controls.
  const windowState: MockWindowState = {
    isMaximized: false,
    isMinimized: false,
    isClosed: false,
    openedUrls: [],
  };

  // Initial spec-exact `index.json` session fixtures covering Research, Work, and Channel modes.
  const sessions: SessionSummary[] = [
    {
      id: "res_01J9X8K2M4N6P8Q0R2S4T6V8W0",
      mode: "research",
      channel: null,
      role: "owner",
      title: "Rust Tauri v2 Android IPC Benchmarks",
      host: "mobile",
      workspace_dir: null,
      created_at: "2026-12-01T15:10:00Z",
      updated_at: "2026-12-01T15:14:22Z",
      message_count: 6,
      pinned: false,
      archived: false,
      content_hash: "sha256:9f86d081884c7d659a2feaa0c55ad015",
    },
    {
      id: "wrk_01J9X9A1B2C3D4E5F6G7H8J9K0",
      mode: "work",
      channel: null,
      role: "owner",
      title: "Implement operon-rs storage layer",
      host: "desktop",
      workspace_dir: "D:\\Operon",
      created_at: "2026-12-01T16:00:00Z",
      updated_at: "2026-12-01T16:30:00Z",
      message_count: 14,
      pinned: true,
      archived: false,
      content_hash: "sha256:4a44dc15364204a80fe80e9039455cc1",
    },
    {
      id: "chn_01J9XA00000000000000000001",
      mode: "work",
      channel: "whatsapp",
      role: "guest",
      title: "Client inquiry on project timeline",
      host: "desktop",
      workspace_dir: null,
      created_at: "2026-12-02T09:00:00Z",
      updated_at: "2026-12-02T09:12:00Z",
      message_count: 4,
      pinned: false,
      archived: false,
      content_hash: "sha256:2c26b46b68ffc68ff99b453c1d304134",
    },
  ];

  /** Emits an unsolicited JSON-RPC 2.0 notification asynchronously to mimic daemon push streams. */
  function emitNotification(method: string, params: Record<string, unknown>): void {
    const raw = JSON.stringify({
      jsonrpc: "2.0",
      method,
      params,
    });
    queueMicrotask(() => {
      for (const listener of notificationListeners) {
        listener(raw);
      }
    });
  }

  /** Formats a JSON-RPC 2.0 success response string. */
  function okReply<T>(id: number | string | null, result: T): string {
    const response: JsonRpcResponse<T> = {
      jsonrpc: "2.0",
      id,
      result,
    };
    return JSON.stringify(response);
  }

  /** Formats a JSON-RPC 2.0 error response string. */
  function errReply(id: number | string | null, code: number, message: string): string {
    const response: JsonRpcResponse = {
      jsonrpc: "2.0",
      id,
      error: { code, message },
    };
    return JSON.stringify(response);
  }

  /** Generates a deterministic ULID-shaped identifier for mock sessions (`res_` / `wrk_`). */
  function nextSessionId(mode: SessionMode): string {
    const prefix = mode === "research" ? "res" : "wrk";
    const suffix = String(sequenceCounter++).padStart(26, "0");
    return `${prefix}_${suffix}`;
  }

  function handleMethod(
    id: number | string | null,
    method: string,
    params: Record<string, unknown>,
  ): string {
    switch (method) {
      case "system.ping":
        return okReply(id, { ok: true, version: "0.1.0-mock" });

      case "system.info":
        return okReply(id, {
          version: "0.1.0-mock",
          os: "windows",
          operon_home: "~/.operon",
          capabilities: {
            has_shell: host !== "mobile",
            has_browser: host === "desktop" || host === "chrome",
            has_channels: host === "desktop",
            has_remote: true,
          },
        });

      // --- Desktop Window Chrome RPCs (intercepted by src-tauri on real Desktop) ---
      case "window.minimize":
        windowState.isMinimized = true;
        return okReply(id, { ok: true });

      case "window.toggle_maximize":
        windowState.isMaximized = !windowState.isMaximized;
        return okReply(id, { maximized: windowState.isMaximized });

      case "window.is_maximized":
        return okReply(id, { maximized: windowState.isMaximized });

      case "window.close":
      case "window.exit":
        windowState.isClosed = true;
        return okReply(id, { ok: true });

      case "window.start_dragging":
        return okReply(id, { ok: true });

      case "shell.open_external": {
        const url = typeof params.url === "string" ? params.url.trim() : "";
        if (!url) {
          return errReply(id, -32602, "Invalid params: url must be a non-empty string");
        }
        windowState.openedUrls.push(url);
        return okReply(id, { ok: true });
      }

      // --- Session Manifest RPCs ---
      case "session.list": {
        const modeFilter = typeof params.mode === "string" ? params.mode : null;
        const filtered = modeFilter
          ? sessions.filter((item) => item.mode === modeFilter)
          : [...sessions];
        return okReply(id, { sessions: filtered });
      }

      case "session.create": {
        const typed = params as SessionCreateParams;
        const mode: SessionMode = typed.mode === "research" ? "research" : "work";
        const now = new Date().toISOString();
        const session: SessionSummary = {
          id: nextSessionId(mode),
          mode,
          channel: null,
          role: "owner",
          title: typed.title?.trim() || (mode === "research" ? "New Research" : "New Conversation"),
          host,
          workspace_dir: mode === "research" ? null : (typed.workspace_dir ?? null),
          created_at: now,
          updated_at: now,
          message_count: 0,
          pinned: false,
          archived: false,
          content_hash: `sha256:mock_${sequenceCounter}`,
        };
        sessions.unshift(session);
        emitNotification("storage.changed", {
          paths: ["~/.operon/index.json"],
          scopes: ["index", "session"],
        });
        return okReply(id, { session });
      }

      default:
        return errReply(id, -32601, `Method not found in mockTransport: ${method}`);
    }
  }

  return {
    label: `Mock Transport (${host})`,
    async sendRaw(payload: string): Promise<string> {
      let req: Partial<JsonRpcRequest>;
      try {
        req = JSON.parse(payload) as Partial<JsonRpcRequest>;
      } catch (err) {
        return errReply(
          null,
          -32700,
          `Parse error: ${err instanceof Error ? err.message : String(err)}`,
        );
      }

      if (req.jsonrpc !== "2.0" || typeof req.method !== "string" || !req.method.trim()) {
        return errReply(req.id ?? null, -32600, "Invalid JSON-RPC 2.0 request");
      }

      const params =
        req.params && typeof req.params === "object" && !Array.isArray(req.params)
          ? req.params
          : {};

      return handleMethod(req.id ?? null, req.method, params);
    },
    onNotification(handler: (rawNotification: string) => void): () => void {
      notificationListeners.add(handler);
      return () => {
        notificationListeners.delete(handler);
      };
    },
  };
}
