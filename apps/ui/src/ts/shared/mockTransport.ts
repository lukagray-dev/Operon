/**
 * Stateful in-memory JSON-RPC 2.0 mock transport (`?mock=1`).
 *
 * Architectural rule (`docs/UI-ARCHITECTURE-AND-MOCKING.md`):
 * All dummy data, simulated desktop window state, Google OAuth fixtures,
 * and fake push notifications live strictly inside this transport module—never
 * inside feature UI modules. When the real Rust backend (`operon-rs` /
 * `operon-bridge` / Tauri Desktop) implements an RPC method, zero lines of
 * feature UI code need to change.
 */

import type { RawRpcTransport } from "./rpc.js";
import type {
  GoogleAccountProfile,
  HostKind,
  JsonRpcRequest,
  JsonRpcResponse,
  OpenInTarget,
  SessionBundle,
  SessionCreateParams,
  SessionMode,
  SessionSummary,
} from "./types.js";

/** Diagnostic snapshot of simulated Desktop native window state. */
export interface MockWindowState {
  isMaximized: boolean;
  isMinimized: boolean;
  isClosed: boolean;
  openedUrls: string[];
  newWindowCount: number;
  openedTargets: Array<{ target: OpenInTarget; path: string }>;
}

/**
 * Inline CSP-safe monochrome avatar SVG (`data:image/svg+xml`) so strict
 * `img-src 'self' data:` policies never block the dummy signed-in profile image.
 */
const DUMMY_GOOGLE_AVATAR_DATA_URI =
  "data:image/svg+xml;utf8," +
  encodeURIComponent(
    `<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 64 64">` +
      `<rect width="64" height="64" rx="32" fill="#262626"/>` +
      `<circle cx="32" cy="24" r="11" fill="#ffffff"/>` +
      `<path d="M14 54c3.5-10 11-15 18-15s14.5 5 18 15" fill="#ffffff"/>` +
      `</svg>`,
  );

const DUMMY_GOOGLE_ACCOUNT: GoogleAccountProfile = {
  sub: "109876543210987654321",
  email: "alex.mercer@operon.dev",
  name: "Alex Mercer",
  avatar_url: DUMMY_GOOGLE_AVATAR_DATA_URI,
};

/**
 * Creates an isolated stateful `RawRpcTransport` for `?mock=1` previews and unit tests.
 * Each invocation gets its own in-memory session manifest, auth state, and window state
 * so tests never leak state across cases.
 */
export function createMockTransport(host: HostKind): RawRpcTransport {
  const notificationListeners = new Set<(rawNotification: string) => void>();
  let sequenceCounter = 1;
  let signedInAccount: GoogleAccountProfile | null = null;

  // Simulated Desktop native window state used by titlebar controls.
  const windowState: MockWindowState = {
    isMaximized: false,
    isMinimized: false,
    isClosed: false,
    openedUrls: [],
    newWindowCount: 0,
    openedTargets: [],
  };

  // Initial spec-exact `index.json` session fixtures covering Research, Project Work,
  // Standalone Work, and Channel sessions.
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
      pinned: true,
      archived: false,
      content_hash: "sha256:9f86d081884c7d659a2feaa0c55ad015",
    },
    {
      id: "res_01J9X8K2M4N6P8Q0R2S4T6V8W1",
      mode: "research",
      channel: null,
      role: "owner",
      title: "Apple Liquid Glass CSS Backdrop Benchmarks",
      host: "desktop",
      workspace_dir: null,
      created_at: "2026-12-02T11:20:00Z",
      updated_at: "2026-12-02T11:42:10Z",
      message_count: 8,
      pinned: false,
      archived: false,
      content_hash: "sha256:b3d9f01884c7d659a2feaa0c55ad0911",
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
      id: "wrk_01J9X9A1B2C3D4E5F6G7H8J9K2",
      mode: "work",
      channel: null,
      role: "owner",
      title: "Build cross-surface Liquid Glass sidebar",
      host: "vscode",
      workspace_dir: "D:\\Operon",
      created_at: "2026-12-03T10:15:00Z",
      updated_at: "2026-12-03T10:45:00Z",
      message_count: 9,
      pinned: false,
      archived: false,
      content_hash: "sha256:7d12dc15364204a80fe80e9039455aa2",
    },
    {
      id: "wrk_01J9X9B1B2C3D4E5F6G7H8J9K1",
      mode: "work",
      channel: null,
      role: "owner",
      title: "Draft weekly release checklist",
      host: "desktop",
      workspace_dir: null,
      created_at: "2026-12-02T14:00:00Z",
      updated_at: "2026-12-02T14:22:00Z",
      message_count: 5,
      pinned: false,
      archived: false,
      content_hash: "sha256:6b21cc15364204a80fe80e9039455dd3",
    },
    {
      id: "chn_01J9XA00000000000000000001",
      mode: "work",
      channel: "whatsapp",
      role: "guest",
      title: "Client inquiry (+9198...)",
      host: null,
      workspace_dir: null,
      created_at: "2026-12-02T09:00:00Z",
      updated_at: "2026-12-02T09:12:00Z",
      message_count: 4,
      pinned: false,
      archived: false,
      content_hash: "sha256:2c26b46b68ffc68ff99b453c1d304134",
    },
    {
      id: "chn_01J9XA00000000000000000002",
      mode: "work",
      channel: "telegram",
      role: "owner",
      title: "Build server status check",
      host: null,
      workspace_dir: null,
      created_at: "2026-12-03T08:30:00Z",
      updated_at: "2026-12-03T08:40:00Z",
      message_count: 3,
      pinned: false,
      archived: false,
      content_hash: "sha256:9f26b46b68ffc68ff99b453c1d304998",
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

  function findSessionIndex(sessionId: unknown): number {
    if (typeof sessionId !== "string" || !sessionId.trim()) {
      return -1;
    }
    return sessions.findIndex((item) => item.id === sessionId);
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

      case "window.new":
        windowState.newWindowCount += 1;
        return okReply(id, { ok: true });

      case "shell.open_external": {
        const url = typeof params.url === "string" ? params.url.trim() : "";
        if (!url) {
          return errReply(id, -32602, "Invalid params: url must be a non-empty string");
        }
        windowState.openedUrls.push(url);
        return okReply(id, { ok: true });
      }

      case "shell.open_in": {
        const target = typeof params.target === "string" ? params.target.trim() : "";
        const path = typeof params.path === "string" ? params.path.trim() : "";
        const validTargets: ReadonlySet<string> = new Set([
          "vscode",
          "antigravity",
          "explorer",
          "terminal",
        ]);
        if (!validTargets.has(target) || !path) {
          return errReply(id, -32602, "Invalid params for shell.open_in");
        }
        windowState.openedTargets.push({ target: target as OpenInTarget, path });
        return okReply(id, { ok: true });
      }

      // --- Google OAuth Mock RPCs ---
      case "auth.status":
        return okReply(id, {
          signed_in: signedInAccount !== null,
          account: signedInAccount,
        });

      case "auth.signin":
        signedInAccount = { ...DUMMY_GOOGLE_ACCOUNT };
        emitNotification("storage.changed", {
          paths: ["~/.operon/config/profile.json"],
          scopes: ["config"],
        });
        return okReply(id, {
          signed_in: true,
          account: signedInAccount,
        });

      case "auth.signout":
        signedInAccount = null;
        emitNotification("storage.changed", {
          paths: ["~/.operon/config/profile.json"],
          scopes: ["config"],
        });
        return okReply(id, {
          signed_in: false,
          account: null,
        });

      // --- Session Manifest RPCs ---
      case "session.list": {
        const modeFilter = typeof params.mode === "string" ? params.mode : null;
        const includeArchived = params.archived === true;
        const query =
          typeof params.query === "string" ? params.query.trim().toLowerCase() : "";

        const filtered = sessions.filter((item) => {
          if (!includeArchived && item.archived) {
            return false;
          }
          if (modeFilter && item.mode !== modeFilter) {
            return false;
          }
          if (query) {
            const titleMatch = item.title.toLowerCase().includes(query);
            const workspaceMatch = (item.workspace_dir ?? "").toLowerCase().includes(query);
            return titleMatch || workspaceMatch;
          }
          return true;
        });
        return okReply(id, { sessions: filtered });
      }

      case "session.get": {
        const idx = findSessionIndex(params.session_id);
        if (idx === -1) {
          return errReply(id, -32602, "Invalid session_id for session.get");
        }
        const summary = sessions[idx];
        const bundle: SessionBundle = {
          version: 1,
          id: summary.id,
          title: summary.title,
          mode: summary.mode,
          role: summary.role,
          host: summary.host,
          channel: summary.channel,
          workspace_dir: summary.workspace_dir,
          created_at: summary.created_at,
          updated_at: summary.updated_at,
          todos:
            summary.mode === "work"
              ? [
                  {
                    id: "todo_01",
                    content: "Inspect existing module boundaries",
                    status: "completed",
                  },
                  {
                    id: "todo_02",
                    content: "Implement cross-surface UI and unit tests",
                    status: "in_progress",
                  },
                ]
              : undefined,
          sources:
            summary.mode === "research"
              ? [
                  {
                    index: 1,
                    title: "Operon Architecture Reference",
                    url: "https://github.com/lukagray-dev/Operon",
                  },
                ]
              : undefined,
          messages: [
            {
              id: `msg_${summary.id}_1`,
              role: "user",
              kind: "message",
              timestamp: summary.created_at,
              content: [{ type: "text", text: `Start working on: ${summary.title}` }],
            },
            {
              id: `msg_${summary.id}_2`,
              role: "assistant",
              kind: "message",
              timestamp: summary.updated_at,
              content: [
                {
                  type: "text",
                  text:
                    summary.mode === "research"
                      ? `Here is the grounded research overview for **${summary.title}** [[1]].`
                      : `Completed initial setup for **${summary.title}**.`,
                },
              ],
            },
          ],
        };
        return okReply(id, { session: bundle });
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
          title:
            typed.title?.trim() ||
            (mode === "research" ? "New Research" : "New Conversation"),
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

      case "session.rename": {
        const idx = findSessionIndex(params.session_id);
        const newTitle = typeof params.title === "string" ? params.title.trim() : "";
        if (idx === -1 || !newTitle) {
          return errReply(id, -32602, "Invalid params for session.rename");
        }
        sessions[idx] = {
          ...sessions[idx],
          title: newTitle,
          updated_at: new Date().toISOString(),
        };
        emitNotification("storage.changed", {
          paths: ["~/.operon/index.json"],
          scopes: ["index", "session"],
        });
        return okReply(id, { session: sessions[idx] });
      }

      case "session.pin": {
        const idx = findSessionIndex(params.session_id);
        if (idx === -1 || typeof params.pinned !== "boolean") {
          return errReply(id, -32602, "Invalid params for session.pin");
        }
        sessions[idx] = {
          ...sessions[idx],
          pinned: params.pinned,
          updated_at: new Date().toISOString(),
        };
        emitNotification("storage.changed", {
          paths: ["~/.operon/index.json"],
          scopes: ["index"],
        });
        return okReply(id, { session: sessions[idx] });
      }

      case "session.archive": {
        const idx = findSessionIndex(params.session_id);
        if (idx === -1 || typeof params.archived !== "boolean") {
          return errReply(id, -32602, "Invalid params for session.archive");
        }
        sessions[idx] = {
          ...sessions[idx],
          archived: params.archived,
          updated_at: new Date().toISOString(),
        };
        emitNotification("storage.changed", {
          paths: ["~/.operon/index.json"],
          scopes: ["index"],
        });
        return okReply(id, { session: sessions[idx] });
      }

      case "session.move": {
        const idx = findSessionIndex(params.session_id);
        if (idx === -1) {
          return errReply(id, -32602, "Invalid session_id for session.move");
        }
        const workspaceDir =
          typeof params.workspace_dir === "string" && params.workspace_dir.trim()
            ? params.workspace_dir.trim()
            : null;
        sessions[idx] = {
          ...sessions[idx],
          workspace_dir: workspaceDir,
          updated_at: new Date().toISOString(),
        };
        emitNotification("storage.changed", {
          paths: ["~/.operon/index.json"],
          scopes: ["index", "session"],
        });
        return okReply(id, { session: sessions[idx] });
      }

      case "session.fork": {
        const idx = findSessionIndex(params.session_id);
        if (idx === -1) {
          return errReply(id, -32602, "Invalid session_id for session.fork");
        }
        const source = sessions[idx];
        const now = new Date().toISOString();
        const forked: SessionSummary = {
          ...source,
          id: nextSessionId(source.mode),
          title: `${source.title} (Fork)`,
          created_at: now,
          updated_at: now,
          pinned: false,
          content_hash: `sha256:fork_${sequenceCounter}`,
        };
        sessions.unshift(forked);
        emitNotification("storage.changed", {
          paths: ["~/.operon/index.json"],
          scopes: ["index", "session"],
        });
        return okReply(id, { session: forked });
      }

      case "session.delete": {
        const idx = findSessionIndex(params.session_id);
        if (idx === -1) {
          return errReply(id, -32602, "Invalid session_id for session.delete");
        }
        sessions.splice(idx, 1);
        emitNotification("storage.changed", {
          paths: ["~/.operon/index.json"],
          scopes: ["index", "session"],
        });
        return okReply(id, { ok: true });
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
