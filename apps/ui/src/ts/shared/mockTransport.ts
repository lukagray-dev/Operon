/**
 * Stateful in-memory JSON-RPC 2.0 mock transport (`?mock=1`).
 *
 * Strictly follows `docs/UI-ARCHITECTURE-AND-MOCKING.md` & `docs/RPC-AND-TRANSPORTS.md`:
 * - Activated ONLY when `?mock=1` is present (or directly instantiated in Node unit tests).
 * - Implements canonical `domain.action` methods, error codes (`-32700`, `-32600`, `-32601`,
 *   `-32602`), and unsolicited `session.event` / `storage.changed` notifications.
 * - Uses spec-exact schemas (`SessionSummary`, `SessionBundle`, `ContentBlock[]`, `work_spans`,
 *   `sources`, `forked_from`, `ProviderInfo[]`) so feature UI code requires zero mock branches.
 */

import type { RawRpcTransport } from "./rpc.js";
import { MockSettingsStore } from "./mockSettingsStore.js";
import type {
  ApprovalDecision,
  ContentBlock,
  ForkedFromMetadata,
  GoogleAccountProfile,
  HostKind,
  JsonRpcRequest,
  JsonRpcResponse,
  MessageFeedbackValue,
  OpenInTarget,
  ProviderInfo,
  ProviderListDefaults,
  SessionBundle,
  SessionContextState,
  SessionCreateParams,
  SessionEventPayload,
  SessionMessage,
  SessionMode,
  SessionSendAttachment,
  SessionSummary,
  SourceEntry,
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

const VALID_OPEN_TARGETS: ReadonlySet<string> = new Set([
  "vscode",
  "antigravity",
  "explorer",
  "terminal",
]);

const VALID_APPROVAL_DECISIONS: ReadonlySet<string> = new Set([
  "allow",
  "deny",
  "allow_once",
  "allow_and_add",
]);

const DEFAULT_PROVIDER_MODELS: ProviderListDefaults = {
  research_provider: "gemini",
  research_model: "gemini-2.5-pro",
  work_provider: "gemini",
  work_model: "gemini-4-hydrogen",
};

const PROVIDERS_CATALOG: readonly ProviderInfo[] = [
  {
    id: "gemini",
    label: "Google Gemini",
    configured: true,
    models: [
      {
        id: "gemini-4-hydrogen",
        label: "Gemini 4 Hydrogen",
        provider: "gemini",
        context_window: 200000,
        supports_vision: true,
        supports_reasoning: true,
      },
      {
        id: "gemini-2.5-pro",
        label: "Gemini 2.5 Pro",
        provider: "gemini",
        context_window: 1000000,
        supports_vision: true,
        supports_reasoning: true,
      },
      {
        id: "gemini-2.5-flash",
        label: "Gemini 2.5 Flash",
        provider: "gemini",
        context_window: 1000000,
        supports_vision: true,
        supports_reasoning: true,
      },
    ],
  },
  {
    id: "anthropic",
    label: "Anthropic",
    configured: true,
    models: [
      {
        id: "claude-sonnet-5-5",
        label: "Sonnet 5.5",
        provider: "anthropic",
        context_window: 200000,
        supports_vision: true,
        supports_reasoning: true,
      },
      {
        id: "claude-sonnet-4-6",
        label: "Claude Sonnet 4.6",
        provider: "anthropic",
        context_window: 200000,
        supports_vision: true,
        supports_reasoning: true,
      },
    ],
  },
  {
    id: "openai",
    label: "OpenAI",
    configured: true,
    models: [
      {
        id: "gpt-5.2",
        label: "GPT-5.2",
        provider: "openai",
        context_window: 400000,
        supports_vision: true,
        supports_reasoning: true,
      },
      {
        id: "o4-mini",
        label: "o4-mini",
        provider: "openai",
        context_window: 200000,
        supports_vision: true,
        supports_reasoning: true,
      },
    ],
  },
  {
    id: "openrouter",
    label: "OpenRouter",
    configured: false,
    models: [
      {
        id: "deepseek/deepseek-r1",
        label: "DeepSeek R1",
        provider: "openrouter",
        context_window: 128000,
        supports_vision: false,
        supports_reasoning: true,
      },
    ],
  },
];

// CSP-safe inline monochrome avatar (`data:image/svg+xml`) so `img-src 'self' data:` never fails.
const MOCK_GOOGLE_ACCOUNT: GoogleAccountProfile = {
  sub: "109876543210987654321",
  email: "alex.mercer@operon.dev",
  name: "Alex Mercer",
  avatar_url:
    "data:image/svg+xml;utf8," +
    encodeURIComponent(
      `<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 64 64">` +
        `<rect width="64" height="64" rx="32" fill="#262626"/>` +
        `<circle cx="32" cy="24" r="11" fill="#ffffff"/>` +
        `<path d="M14 54c3.5-10 11-15 18-15s14.5 5 18 15" fill="#ffffff"/>` +
        `</svg>`,
    ),
};

function createInitialManifest(): SessionSummary[] {
  // Minimum canonical coverage per `docs/UI-ARCHITECTURE-AND-MOCKING.md` §4.2.1:
  // AI Research (`res_`), Project Work (`wrk_`), standalone Work (`wrk_`), and Guest Channel (`chn_`).
  return [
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
      message_count: 2,
      pinned: true,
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
      message_count: 2,
      pinned: true,
      archived: false,
      content_hash: "sha256:4a44dc15364204a80fe80e9039455cc1",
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
      message_count: 2,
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
      message_count: 2,
      pinned: false,
      archived: false,
      content_hash: "sha256:2c26b46b68ffc68ff99b453c1d304134",
    },
  ];
}

function okReply<T>(id: number | string | null, result: T): string {
  const response: JsonRpcResponse<T> = { jsonrpc: "2.0", id, result };
  return JSON.stringify(response);
}

function errReply(id: number | string | null, code: number, message: string): string {
  const response: JsonRpcResponse = { jsonrpc: "2.0", id, error: { code, message } };
  return JSON.stringify(response);
}

function scheduleUnrefTimer(fn: () => void, delayMs: number): ReturnType<typeof setTimeout> {
  const handle = setTimeout(fn, delayMs);
  if (typeof handle === "object" && handle !== null && "unref" in handle) {
    (handle as { unref: () => void }).unref();
  }
  return handle;
}

/**
 * Creates an isolated stateful `RawRpcTransport` for `?mock=1` previews and unit tests.
 * Each instance holds its own manifest, transcripts, OAuth state, and window state.
 */
export function createMockTransport(host: HostKind): RawRpcTransport {
  const notificationListeners = new Set<(rawNotification: string) => void>();
  let seq = 1;
  let signedInAccount: GoogleAccountProfile | null = null;
  let connectedRemoteId: string | null = null;

  const windowState: MockWindowState = {
    isMaximized: false,
    isMinimized: false,
    isClosed: false,
    openedUrls: [],
    newWindowCount: 0,
    openedTargets: [],
  };

  const sessions = createInitialManifest();
  const workspaceBranches = new Map<string, { current: string; branches: string[] }>([
    ["D:\\Operon", { current: "main", branches: ["main", "feat/input-panel", "fix/rpc-bridge"] }],
  ]);

  const sessionMessages = new Map<string, SessionMessage[]>();
  const sessionContexts = new Map<string, SessionContextState>();
  const sessionSources = new Map<string, SourceEntry[]>();
  const sessionForkedFrom = new Map<string, ForkedFromMetadata>();
  const activeTurns = new Map<
    string,
    { cancelled: boolean; timers: ReturnType<typeof setTimeout>[] }
  >();
  const pendingQuestions = new Map<string, { sessionId: string; model: string }>();
  const pendingApprovals = new Map<
    string,
    { sessionId: string; tool: string; callId: string; model: string; path: string | null }
  >();
  const providersCatalog: ProviderInfo[] = PROVIDERS_CATALOG.map((p) => ({
    ...p,
    models: p.models.map((m) => ({ ...m })),
  }));
  let providerDefaults: ProviderListDefaults = { ...DEFAULT_PROVIDER_MODELS };

  const defaultContextForMode = (mode: SessionMode, seeded = false): SessionContextState => ({
    context_window_limit: mode === "research" ? 1000000 : 200000,
    last_input_tokens: seeded ? (mode === "research" ? 14280 : 18420) : 0,
    compaction_threshold_ratio: 0.95,
    active_from_message_index: 0,
  });

  const emitNotification = (method: string, params: Record<string, unknown>): void => {
    const raw = JSON.stringify({ jsonrpc: "2.0", method, params });
    queueMicrotask(() => {
      for (const listener of notificationListeners) {
        listener(raw);
      }
    });
  };

  const emitSessionEvent = (sessionId: string, event: SessionEventPayload): void => {
    emitNotification("session.event", { session_id: sessionId, event });
  };

  const emitStorageChanged = (
    paths: string[],
    scopes: Array<"index" | "config" | "memory" | "session">,
  ): void => {
    emitNotification("storage.changed", { paths, scopes });
  };

  const settingsStore = new MockSettingsStore({
    getSignedInAccount: () => signedInAccount,
    getProviderCatalog: () => providersCatalog,
    getProviderDefaults: () => providerDefaults,
    setProviderConfigured: (providerId, configured) => {
      const target = providersCatalog.find((p) => p.id === providerId);
      if (target) {
        target.configured = configured;
      }
    },
    setProviderDefaults: (nextDefaults) => {
      providerDefaults = { ...nextDefaults };
    },
    emitStorageChanged,
  });

  const nextId = (prefix: string): string => `${prefix}_${String(seq++).padStart(26, "0")}`;

  const findSessionIdx = (sessionId: unknown): number => {
    if (typeof sessionId !== "string" || !sessionId.trim()) return -1;
    return sessions.findIndex((s) => s.id === sessionId);
  };

  const getOrInitContext = (summary: SessionSummary): SessionContextState => {
    let ctx = sessionContexts.get(summary.id);
    if (!ctx) {
      ctx = defaultContextForMode(summary.mode, summary.message_count > 0);
      sessionContexts.set(summary.id, ctx);
    }
    return ctx;
  };

  const cancelActiveTurn = (sessionId: string): boolean => {
    const active = activeTurns.get(sessionId);
    if (!active) return false;
    active.cancelled = true;
    for (const timer of active.timers) {
      clearTimeout(timer);
    }
    activeTurns.delete(sessionId);
    return true;
  };

  const buildSessionBundle = (summary: SessionSummary): SessionBundle => ({
    version: 1,
    id: summary.id,
    title: summary.title,
    mode: summary.mode,
    role: summary.role,
    host: summary.host,
    channel: summary.channel,
    forked_from: sessionForkedFrom.get(summary.id) ?? null,
    workspace_dir: summary.workspace_dir,
    provider:
      summary.mode === "research"
        ? providerDefaults.research_provider
        : providerDefaults.work_provider,
    model:
      summary.mode === "research" ? providerDefaults.research_model : providerDefaults.work_model,
    created_at: summary.created_at,
    updated_at: summary.updated_at,
    context: { ...getOrInitContext(summary) },
    sources:
      summary.mode === "research"
        ? structuredClone(sessionSources.get(summary.id) ?? [])
        : undefined,
    messages: structuredClone(sessionMessages.get(summary.id) ?? []),
  });

  /** Finalizes any simulated assistant turn (normal, ask resume, or approval resume). */
  const completeTurn = (opts: {
    sessionId: string;
    spanId: string;
    model: string;
    replyText: string;
    extraPreMessages?: SessionMessage[];
    workSpans?: SessionMessage["work_spans"];
    citedSources?: number[];
  }): void => {
    const {
      sessionId,
      spanId,
      model,
      replyText,
      extraPreMessages = [],
      workSpans,
      citedSources,
    } = opts;
    emitSessionEvent(sessionId, {
      type: "WorkSpanClosed",
      span_id: spanId,
      duration_ms: 950,
      before_content_index: 0,
    });

    const idx = findSessionIdx(sessionId);
    if (idx !== -1) {
      const ctx = getOrInitContext(sessions[idx]);
      emitSessionEvent(sessionId, {
        type: "TokenUsageUpdated",
        input_tokens: ctx.last_input_tokens,
        output_tokens: Math.max(24, replyText.length),
        context_window_limit: ctx.context_window_limit,
      });

      const nowIso = new Date().toISOString();
      const list = sessionMessages.get(sessionId) ?? [];
      list.push(...extraPreMessages, {
        id: `msg_${sessionId}_${seq++}`,
        role: "assistant",
        kind: "message",
        timestamp: nowIso,
        model,
        feedback: null,
        feedback_updated_at: null,
        work_spans: workSpans,
        cited_source_indices: citedSources,
        content: [{ type: "text", text: replyText }],
      });
      sessionMessages.set(sessionId, list);
      sessions[idx] = {
        ...sessions[idx],
        message_count: list.filter((m) => m.role === "user" || m.role === "assistant").length,
        updated_at: nowIso,
      };
    }

    emitSessionEvent(sessionId, { type: "TurnComplete" });
    emitSessionEvent(sessionId, { type: "Done" });
    emitStorageChanged([`~/.operon/sessions/${sessionId}.json`], ["index", "session"]);
    activeTurns.delete(sessionId);
  };

  // Seed concise spec-exact transcripts matching `docs/UI-ARCHITECTURE-AND-MOCKING.md` §4.2.1.
  for (const summary of sessions) {
    getOrInitContext(summary);
    if (summary.mode === "research") {
      sessionSources.set(summary.id, [
        {
          index: 1,
          title: "Operon Architecture Reference",
          url: "https://github.com/lukagray-dev/Operon",
          domain: "github.com",
        },
      ]);
    }
    sessionMessages.set(summary.id, [
      {
        id: `msg_${summary.id}_1`,
        role: "user",
        kind: "message",
        timestamp: summary.created_at,
        content: [{ type: "text", text: summary.title }],
      },
      {
        id: `msg_${summary.id}_2`,
        role: "assistant",
        kind: "message",
        timestamp: summary.updated_at,
        provider: "gemini",
        model:
          summary.mode === "research"
            ? DEFAULT_PROVIDER_MODELS.research_model
            : DEFAULT_PROVIDER_MODELS.work_model,
        feedback: null,
        feedback_updated_at: null,
        work_spans: [
          {
            id: `span_${summary.id}_1`,
            started_at: summary.created_at,
            ended_at: summary.updated_at,
            duration_ms: 2100,
            before_content_index: 0,
          },
        ],
        cited_source_indices: summary.mode === "research" ? [1] : undefined,
        content: [
          {
            type: "text",
            text:
              summary.mode === "research"
                ? `Overview for **${summary.title}** [[1]].`
                : `Ready to work on **${summary.title}**.`,
          },
        ],
      },
    ]);
  }

  function handleSendTurn(
    idx: number,
    params: Record<string, unknown>,
    id: number | string | null,
  ): string {
    const text = typeof params.text === "string" ? params.text.trim() : "";
    const attachments = Array.isArray(params.attachments)
      ? (params.attachments as SessionSendAttachment[])
      : [];
    if (!text && attachments.length === 0) {
      return errReply(id, -32602, "session.send requires non-empty text or attachments");
    }

    const summary = sessions[idx];
    cancelActiveTurn(summary.id);
    const now = new Date().toISOString();

    const userBlocks: ContentBlock[] = [];
    if (text) userBlocks.push({ type: "text", text });
    for (const att of attachments) {
      userBlocks.push({
        type: "media_ref",
        media_id: `med_${seq++}`,
        mime_type: att.mime_type || "application/octet-stream",
        filename: att.filename || "attachment",
        size_bytes: att.size_bytes || 0,
      });
    }

    const transcript = sessionMessages.get(summary.id) ?? [];
    transcript.push({
      id: `msg_${summary.id}_${seq++}`,
      role: "user",
      kind: "message",
      timestamp: now,
      content: userBlocks,
    });
    sessionMessages.set(summary.id, transcript);

    const isDefaultTitle = summary.title === "New Conversation" || summary.title === "New Research";
    sessions[idx] = {
      ...summary,
      title:
        summary.message_count === 0 && isDefaultTitle && text ? text.slice(0, 48) : summary.title,
      message_count: transcript.filter((m) => m.role === "user" || m.role === "assistant").length,
      updated_at: now,
    };
    emitStorageChanged(
      [`~/.operon/index.json`, `~/.operon/sessions/${summary.id}.json`],
      ["index", "session"],
    );

    const selectedModel =
      typeof params.model === "string" && params.model.trim()
        ? params.model.trim()
        : summary.mode === "research"
          ? providerDefaults.research_model
          : providerDefaults.work_model;

    const ctx = getOrInitContext(summary);
    const modelInfo = providersCatalog.flatMap((p) => p.models).find((m) => m.id === selectedModel);
    if (modelInfo) ctx.context_window_limit = modelInfo.context_window;
    ctx.last_input_tokens = Math.min(
      ctx.context_window_limit,
      ctx.last_input_tokens + Math.max(1200, Math.round((text.length + 120) * 18)),
    );

    const turnState = { cancelled: false, timers: [] as ReturnType<typeof setTimeout>[] };
    activeTurns.set(summary.id, turnState);

    const sessionId = summary.id;
    const spanId = `span_${seq++}`;
    const callId = `call_${seq++}`;
    const lower = text.toLowerCase();

    // Interactive pause flows for automated RPC testing (`AskQuestion` / `ApprovalRequired` / `OutOfBoundsDirPrompt`).
    if (lower.includes("ask") && !lower.includes("verify input")) {
      const reqId = `ask_${seq++}`;
      pendingQuestions.set(reqId, { sessionId, model: selectedModel });
      turnState.timers.push(
        scheduleUnrefTimer(() => {
          if (turnState.cancelled) return;
          emitSessionEvent(sessionId, { type: "WorkSpanTick", span_id: spanId, duration_ms: 350 });
          emitSessionEvent(sessionId, {
            type: "AskQuestion",
            request_id: reqId,
            question: "Select next step?",
            options: ["Proceed", "Skip"],
          });
        }, 40),
      );
      return okReply(id, { accepted: true });
    }

    if (lower.includes("oob") || lower.includes("approve") || lower.includes("permission")) {
      const isOob = lower.includes("oob") || lower.includes("out-of-bounds");
      const reqId = `perm_${seq++}`;
      const tool = isOob ? "read_files" : "run_command";
      const path = isOob ? "C:\\ExternalProject\\config.json" : "D:\\Operon";
      pendingApprovals.set(reqId, { sessionId, tool, callId, model: selectedModel, path });
      turnState.timers.push(
        scheduleUnrefTimer(() => {
          if (turnState.cancelled) return;
          emitSessionEvent(sessionId, { type: "WorkSpanTick", span_id: spanId, duration_ms: 350 });
          emitSessionEvent(sessionId, { type: "ToolCallStart", call_id: callId, name: tool });
          emitSessionEvent(
            sessionId,
            isOob
              ? {
                  type: "OutOfBoundsDirPrompt",
                  request_id: reqId,
                  tool,
                  path,
                  reason: "Path is outside profiles.owner.allowed_directories",
                  args_json: JSON.stringify({ paths: [path] }),
                }
              : {
                  type: "ApprovalRequired",
                  request_id: reqId,
                  tool,
                  path,
                  reason: "Tool policy requires approval",
                  args_json: JSON.stringify({ command: "npm test" }),
                },
          );
        }, 40),
      );
      return okReply(id, { accepted: true });
    }

    // Standard streamed turn simulation (`WorkSpanTick` -> `ToolCall*` -> `TextDelta` -> `Done`).
    const toolName = summary.mode === "research" ? "web_search" : "read_files";
    const toolInput: Record<string, unknown> =
      summary.mode === "research"
        ? { query: text || "Operon", max_results: 3 }
        : { paths: ["apps/ui/src/ts/app.ts"] };
    const toolArgsJson = JSON.stringify(toolInput);
    const toolResult =
      summary.mode === "research"
        ? "[1] Operon Architecture Reference — https://github.com/lukagray-dev/Operon"
        : "bootstrap();";
    const replyText =
      summary.mode === "research"
        ? `Summary for **${text || "request"}** [[1]].`
        : `Handled **${text || "request"}** using \`${selectedModel}\`.`;
    const half = Math.max(1, Math.floor(replyText.length / 2));

    turnState.timers.push(
      scheduleUnrefTimer(() => {
        if (turnState.cancelled) return;
        emitSessionEvent(sessionId, { type: "WorkSpanTick", span_id: spanId, duration_ms: 400 });
        emitSessionEvent(sessionId, {
          type: "ThinkingDelta",
          text: `Processing "${text || "attachments"}" in ${summary.mode} mode.`,
        });
        emitSessionEvent(sessionId, { type: "ToolCallStart", call_id: callId, name: toolName });
        emitSessionEvent(sessionId, {
          type: "ToolCallArgsReady",
          call_id: callId,
          name: toolName,
          args_json: toolArgsJson,
        });
      }, 30),
      scheduleUnrefTimer(() => {
        if (turnState.cancelled) return;
        emitSessionEvent(sessionId, {
          type: "ToolCallResult",
          call_id: callId,
          name: toolName,
          is_error: false,
          duration_ms: 42,
          content: toolResult,
        });
        emitSessionEvent(sessionId, { type: "TextDelta", text: replyText.slice(0, half) });
      }, 80),
      scheduleUnrefTimer(() => {
        if (turnState.cancelled) return;
        emitSessionEvent(sessionId, { type: "TextDelta", text: replyText.slice(half) });
      }, 120),
      scheduleUnrefTimer(() => {
        if (turnState.cancelled) return;
        const nowIso = new Date().toISOString();
        completeTurn({
          sessionId,
          spanId,
          model: selectedModel,
          replyText,
          citedSources: summary.mode === "research" ? [1] : undefined,
          workSpans: [
            {
              id: spanId,
              started_at: nowIso,
              ended_at: nowIso,
              duration_ms: 950,
              before_content_index: 0,
            },
          ],
          extraPreMessages: [
            {
              id: `msg_${sessionId}_${seq++}`,
              role: "assistant",
              kind: "message",
              timestamp: nowIso,
              model: selectedModel,
              content: [
                {
                  type: "thinking",
                  text: `Processing "${text || "attachments"}" in ${summary.mode} mode.`,
                },
                { type: "tool_use", id: callId, name: toolName, input: toolInput },
              ],
            },
            {
              id: `msg_${sessionId}_${seq++}`,
              role: "tool",
              kind: "tool_result",
              timestamp: nowIso,
              content: [
                {
                  type: "tool_result",
                  tool_use_id: callId,
                  name: toolName,
                  is_error: false,
                  duration_ms: 42,
                  content: toolResult,
                },
              ],
            },
          ],
        });
      }, 160),
    );

    return okReply(id, { accepted: true });
  }

  function handleMethod(
    id: number | string | null,
    method: string,
    params: Record<string, unknown>,
  ): string {
    switch (method) {
      case "system.ping":
        return okReply(id, { ok: true, version: "0.1.0" });

      case "system.info":
        return okReply(id, {
          version: "0.1.0",
          os: "windows",
          operon_home: "~/.operon",
          capabilities: {
            has_shell: host !== "mobile",
            has_browser: host === "desktop" || host === "chrome",
            has_channels: host === "desktop",
            has_remote: true,
          },
        });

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
        if (!url) return errReply(id, -32602, "Invalid params: url must be a non-empty string");
        windowState.openedUrls.push(url);
        return okReply(id, { ok: true });
      }

      case "shell.open_in": {
        const target = typeof params.target === "string" ? params.target.trim() : "";
        const path = typeof params.path === "string" ? params.path.trim() : "";
        if (!VALID_OPEN_TARGETS.has(target) || !path) {
          return errReply(id, -32602, "Invalid params for shell.open_in");
        }
        windowState.openedTargets.push({ target: target as OpenInTarget, path });
        return okReply(id, { ok: true });
      }

      case "auth.status":
        return okReply(id, { signed_in: signedInAccount !== null, account: signedInAccount });

      case "auth.signin":
        signedInAccount = { ...MOCK_GOOGLE_ACCOUNT };
        emitStorageChanged(["~/.operon/config/profile.json"], ["config"]);
        return okReply(id, { signed_in: true, account: signedInAccount });

      case "auth.signout":
        signedInAccount = null;
        emitStorageChanged(["~/.operon/config/profile.json"], ["config"]);
        return okReply(id, { signed_in: false, account: null });

      case "sync.now":
        emitStorageChanged(["~/.operon/index.json"], ["index"]);
        return okReply(id, { ok: true, synced_at: new Date().toISOString() });

      case "remote.devices":
        return okReply(id, {
          devices:
            host === "mobile"
              ? [
                  {
                    device_id: "dev_desktop_01",
                    name: "Workstation",
                    host: "desktop",
                    online: true,
                  },
                ]
              : [],
        });

      case "remote.status":
        return okReply(id, { connected: connectedRemoteId !== null, device_id: connectedRemoteId });

      case "remote.connect": {
        const deviceId = typeof params.device_id === "string" ? params.device_id.trim() : "";
        if (!deviceId) return errReply(id, -32602, "Invalid device_id for remote.connect");
        connectedRemoteId = deviceId;
        return okReply(id, { connected: true, device_id: connectedRemoteId });
      }

      case "remote.disconnect":
        connectedRemoteId = null;
        return okReply(id, { connected: false, device_id: null });

      case "provider.list":
        return okReply(id, {
          providers: providersCatalog.map((p) => ({
            ...p,
            models: p.models.map((m) => ({ ...m })),
          })),
          defaults: { ...providerDefaults },
        });

      case "workspace.branches":
      case "workspace.checkout": {
        const workspaceDir =
          typeof params.workspace_dir === "string" ? params.workspace_dir.trim() : "";
        if (!workspaceDir) return errReply(id, -32602, "Invalid workspace_dir");
        let entry = workspaceBranches.get(workspaceDir);
        if (!entry) {
          entry = { current: "main", branches: ["main", "develop"] };
          workspaceBranches.set(workspaceDir, entry);
        }
        if (method === "workspace.checkout") {
          const branch = typeof params.branch === "string" ? params.branch.trim() : "";
          if (!branch) return errReply(id, -32602, "Invalid params for workspace.checkout");
          if (!entry.branches.includes(branch)) entry.branches.push(branch);
          entry.current = branch;
          return okReply(id, { workspace_dir: workspaceDir, current_branch: entry.current });
        }
        return okReply(id, {
          workspace_dir: workspaceDir,
          current_branch: entry.current,
          branches: [...entry.branches],
        });
      }

      case "session.list": {
        const modeFilter = typeof params.mode === "string" ? params.mode : null;
        const includeArchived = params.archived === true;
        const query = typeof params.query === "string" ? params.query.trim().toLowerCase() : "";
        const filtered = sessions.filter((item) => {
          if (!includeArchived && item.archived) return false;
          if (modeFilter && item.mode !== modeFilter) return false;
          if (!query) return true;
          return (
            item.title.toLowerCase().includes(query) ||
            (item.workspace_dir ?? "").toLowerCase().includes(query)
          );
        });
        return okReply(id, { sessions: filtered });
      }

      case "session.get": {
        const idx = findSessionIdx(params.session_id);
        if (idx === -1) return errReply(id, -32602, "Invalid session_id for session.get");
        return okReply(id, { session: buildSessionBundle(sessions[idx]) });
      }

      case "session.create": {
        const typed = params as SessionCreateParams;
        const mode: SessionMode = typed.mode === "research" ? "research" : "work";
        const now = new Date().toISOString();
        const session: SessionSummary = {
          id: nextId(mode === "research" ? "res" : "wrk"),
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
          content_hash: `sha256:${seq}`,
        };
        sessions.unshift(session);
        sessionMessages.set(session.id, []);
        sessionContexts.set(session.id, defaultContextForMode(mode, false));
        emitStorageChanged(["~/.operon/index.json"], ["index", "session"]);
        return okReply(id, { session });
      }

      case "session.send": {
        const idx = findSessionIdx(params.session_id);
        return idx === -1
          ? errReply(id, -32602, "Invalid session_id for session.send")
          : handleSendTurn(idx, params, id);
      }

      case "session.cancel": {
        const sessionId = typeof params.session_id === "string" ? params.session_id.trim() : "";
        if (!sessionId) return errReply(id, -32602, "Invalid session_id for session.cancel");
        cancelActiveTurn(sessionId);
        emitSessionEvent(sessionId, { type: "Cancelled" });
        emitSessionEvent(sessionId, { type: "Done" });
        return okReply(id, { ok: true });
      }

      case "ask.respond": {
        const sessionId = typeof params.session_id === "string" ? params.session_id.trim() : "";
        const requestId = typeof params.request_id === "string" ? params.request_id.trim() : "";
        const answer = typeof params.answer === "string" ? params.answer.trim() : "";
        if (!sessionId || !requestId || !answer)
          return errReply(id, -32602, "Invalid params for ask.respond");
        const pending = pendingQuestions.get(requestId);
        pendingQuestions.delete(requestId);
        const turnState = activeTurns.get(sessionId) ?? { cancelled: false, timers: [] };
        activeTurns.set(sessionId, turnState);
        turnState.timers.push(
          scheduleUnrefTimer(() => {
            if (turnState.cancelled) return;
            const followUp = `Proceeding with: **${answer}**.`;
            emitSessionEvent(sessionId, { type: "TextDelta", text: followUp });
            completeTurn({
              sessionId,
              spanId: `span_ask_${seq++}`,
              model: pending?.model ?? providerDefaults.work_model,
              replyText: followUp,
            });
          }, 50),
        );
        return okReply(id, { ok: true });
      }

      case "approval.respond": {
        const sessionId = typeof params.session_id === "string" ? params.session_id.trim() : "";
        const requestId = typeof params.request_id === "string" ? params.request_id.trim() : "";
        const decision = typeof params.decision === "string" ? params.decision.trim() : "";
        if (!sessionId || !requestId || !VALID_APPROVAL_DECISIONS.has(decision)) {
          return errReply(id, -32602, "Invalid params for approval.respond");
        }
        const pending = pendingApprovals.get(requestId);
        pendingApprovals.delete(requestId);
        if (decision === "allow_and_add" && pending?.path) {
          settingsStore.addOwnerAllowedDirectory(pending.path);
        }
        const turnState = activeTurns.get(sessionId) ?? { cancelled: false, timers: [] };
        activeTurns.set(sessionId, turnState);
        const denied = decision === "deny";
        const tool = pending?.tool ?? "run_command";
        const callId = pending?.callId ?? `call_perm_${seq++}`;
        const replyText = denied
          ? `Action \`${tool}\` declined (\`${decision}\`).`
          : `Completed \`${tool}\` (\`${decision}\`).`;

        turnState.timers.push(
          scheduleUnrefTimer(() => {
            if (turnState.cancelled) return;
            emitSessionEvent(sessionId, {
              type: "ToolCallResult",
              call_id: callId,
              name: tool,
              is_error: denied,
              duration_ms: 48,
              content: denied ? `DECLINED: ${tool}` : "Command exited with code 0.",
            });
            emitSessionEvent(sessionId, { type: "TextDelta", text: replyText });
            completeTurn({
              sessionId,
              spanId: `span_perm_${seq++}`,
              model: pending?.model ?? providerDefaults.work_model,
              replyText,
            });
          }, 50),
        );
        return okReply(id, { ok: true, decision: decision as ApprovalDecision });
      }

      case "session.rename": {
        const idx = findSessionIdx(params.session_id);
        const title = typeof params.title === "string" ? params.title.trim() : "";
        if (idx === -1 || !title) return errReply(id, -32602, "Invalid params for session.rename");
        sessions[idx] = { ...sessions[idx], title, updated_at: new Date().toISOString() };
        emitStorageChanged(["~/.operon/index.json"], ["index", "session"]);
        return okReply(id, { session: sessions[idx] });
      }

      case "session.pin": {
        const idx = findSessionIdx(params.session_id);
        if (idx === -1 || typeof params.pinned !== "boolean")
          return errReply(id, -32602, "Invalid params for session.pin");
        sessions[idx] = {
          ...sessions[idx],
          pinned: params.pinned,
          updated_at: new Date().toISOString(),
        };
        emitStorageChanged(["~/.operon/index.json"], ["index"]);
        return okReply(id, { session: sessions[idx] });
      }

      case "session.archive": {
        const idx = findSessionIdx(params.session_id);
        if (idx === -1 || typeof params.archived !== "boolean")
          return errReply(id, -32602, "Invalid params for session.archive");
        sessions[idx] = {
          ...sessions[idx],
          archived: params.archived,
          updated_at: new Date().toISOString(),
        };
        emitStorageChanged(["~/.operon/index.json"], ["index"]);
        return okReply(id, { session: sessions[idx] });
      }

      case "session.move": {
        const idx = findSessionIdx(params.session_id);
        if (idx === -1) return errReply(id, -32602, "Invalid session_id for session.move");
        const workspaceDir =
          typeof params.workspace_dir === "string" && params.workspace_dir.trim()
            ? params.workspace_dir.trim()
            : null;
        sessions[idx] = {
          ...sessions[idx],
          workspace_dir: workspaceDir,
          updated_at: new Date().toISOString(),
        };
        emitStorageChanged(["~/.operon/index.json"], ["index", "session"]);
        return okReply(id, { session: sessions[idx] });
      }

      case "session.feedback": {
        const idx = findSessionIdx(params.session_id);
        const messageId = typeof params.message_id === "string" ? params.message_id.trim() : "";
        const feedback = params.feedback as MessageFeedbackValue;
        if (
          idx === -1 ||
          !messageId ||
          (feedback !== "like" && feedback !== "dislike" && feedback !== null)
        ) {
          return errReply(id, -32602, "Invalid params for session.feedback");
        }
        const msg = (sessionMessages.get(sessions[idx].id) ?? []).find(
          (m) => m.id === messageId && m.role === "assistant",
        );
        if (!msg) return errReply(id, -32602, "Target assistant message not found");
        const updatedAt = feedback === null ? null : new Date().toISOString();
        msg.feedback = feedback;
        msg.feedback_updated_at = updatedAt;
        emitStorageChanged([`~/.operon/sessions/${sessions[idx].id}.json`], ["session"]);
        return okReply(id, { ok: true, feedback, feedback_updated_at: updatedAt });
      }

      case "session.rollback": {
        const idx = findSessionIdx(params.session_id);
        const messageId = typeof params.message_id === "string" ? params.message_id.trim() : "";
        if (idx === -1 || !messageId)
          return errReply(id, -32602, "Invalid params for session.rollback");
        const summary = sessions[idx];
        cancelActiveTurn(summary.id);
        const list = sessionMessages.get(summary.id) ?? [];
        const targetIndex = list.findIndex((m) => m.id === messageId);
        if (targetIndex === -1)
          return errReply(id, -32602, "Target message_id not found for session.rollback");
        let cutoff = params.inclusive === true ? targetIndex + 1 : targetIndex;
        while (cutoff > 0 && list[cutoff - 1]?.kind === "turn_timestamp") cutoff -= 1;
        const kept = list.slice(0, cutoff);
        sessionMessages.set(summary.id, kept);

        const ctx = getOrInitContext(summary);
        if (ctx.active_from_message_index >= kept.length) ctx.active_from_message_index = 0;
        const lastUsage = [...kept]
          .reverse()
          .find((m) => m.role === "assistant" && typeof m.usage?.input_tokens === "number");
        ctx.last_input_tokens = lastUsage?.usage?.input_tokens ?? 0;

        sessions[idx] = {
          ...summary,
          message_count: kept.filter((m) => m.role === "user" || m.role === "assistant").length,
          updated_at: new Date().toISOString(),
        };
        emitStorageChanged(
          ["~/.operon/index.json", `~/.operon/sessions/${summary.id}.json`],
          ["index", "session"],
        );
        return okReply(id, { session: buildSessionBundle(sessions[idx]) });
      }

      case "session.fork": {
        const idx = findSessionIdx(params.session_id);
        if (idx === -1) return errReply(id, -32602, "Invalid session_id for session.fork");
        const source = sessions[idx];
        const now = new Date().toISOString();
        const messageId =
          typeof params.message_id === "string" && params.message_id.trim()
            ? params.message_id.trim()
            : null;
        let cloned = structuredClone(sessionMessages.get(source.id) ?? []);
        if (messageId) {
          const cutIdx = cloned.findIndex((m) => m.id === messageId);
          if (cutIdx !== -1) cloned = cloned.slice(0, cutIdx + 1);
        }
        const forked: SessionSummary = {
          ...source,
          id: nextId(source.mode === "research" ? "res" : "wrk"),
          title: `${source.title} (Fork)`,
          created_at: now,
          updated_at: now,
          message_count: cloned.filter((m) => m.role === "user" || m.role === "assistant").length,
          pinned: false,
          content_hash: `sha256:fork_${seq}`,
        };
        sessions.unshift(forked);
        sessionMessages.set(forked.id, cloned);
        sessionContexts.set(forked.id, {
          ...getOrInitContext(source),
          active_from_message_index: 0,
        });
        const srcList = sessionSources.get(source.id);
        if (srcList) sessionSources.set(forked.id, structuredClone(srcList));
        if (messageId) {
          sessionForkedFrom.set(forked.id, {
            session_id: source.id,
            message_id: messageId,
            forked_at: now,
          });
        }
        emitStorageChanged(["~/.operon/index.json"], ["index", "session"]);
        return okReply(id, { session: forked });
      }

      case "session.delete": {
        const idx = findSessionIdx(params.session_id);
        if (idx === -1) return errReply(id, -32602, "Invalid session_id for session.delete");
        const [removed] = sessions.splice(idx, 1);
        cancelActiveTurn(removed.id);
        sessionMessages.delete(removed.id);
        sessionContexts.delete(removed.id);
        emitStorageChanged(["~/.operon/index.json"], ["index", "session"]);
        return okReply(id, { ok: true });
      }

      default: {
        const settingsReply = settingsStore.handleRpc(method, params);
        if (settingsReply.handled) {
          if (settingsReply.error) {
            return errReply(id, settingsReply.error.code, settingsReply.error.message);
          }
          return okReply(id, settingsReply.result);
        }
        return errReply(id, -32601, `Method not found in mockTransport: ${method}`);
      }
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
