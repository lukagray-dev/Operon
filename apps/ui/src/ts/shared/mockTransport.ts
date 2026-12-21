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

import type { SavedSideChat } from "../right-sidebar/main-content/side-question/types.js";
import type { RawRpcTransport } from "./rpc.js";
import {
  DEFAULT_PROVIDER_MODELS,
  MOCK_GOOGLE_ACCOUNT,
  PROVIDERS_CATALOG,
  VALID_APPROVAL_DECISIONS,
  VALID_OPEN_TARGETS,
  createInitialManifest,
  defaultContextForMode,
  seedInitialSessions,
  type MockWindowState,
} from "./mockSessionFixtures.js";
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

export type { MockWindowState };

function okReply<T>(id: number | string | null, result: T): string {
  const response: JsonRpcResponse<T> = { jsonrpc: "2.0", id, result };
  return JSON.stringify(response);
}

function errReply(id: number | string | null, code: number, message: string): string {
  const response: JsonRpcResponse = { jsonrpc: "2.0", id, error: { code, message } };
  return JSON.stringify(response);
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
  // File content and the mock Git index persist across sidebar RPC requests.
  const viewerFiles: Record<string, string> = {
    "crates/operon-rs/src/config/atomic.rs":
      "pub async fn write_atomic(path: &Path, bytes: &[u8]) -> Result<()> {\n    Ok(())\n}",
    ".operon/SUMMARY.md": "# Walkthrough\n\nImplemented atomic writes and verified unit tests.",
    "src/main.rs": 'fn main() {\n    println!("Operon");\n}',
    "Cargo.toml": '[workspace]\nmembers = ["crates/operon-rs"]',
    "README.md": "# Operon",
  };
  const viewerRevisions = new Map<string, string>();
  const viewerHead: Record<string, string> = {
    "crates/operon-rs/src/config/atomic.rs": "pub fn write_atomic() {}",
    "src/main.rs": "",
    "Cargo.toml": viewerFiles["Cargo.toml"],
    "README.md": viewerFiles["README.md"],
  };
  const stagedPath = "crates/operon-rs/src/config/atomic.rs";
  let stagedText: string | undefined = viewerFiles[stagedPath];
  const workspaceBranches = new Map<string, { current: string; branches: string[] }>([
    ["D:\\Operon", { current: "main", branches: ["main", "feat/input-panel", "fix/rpc-bridge"] }],
  ]);

  const sessionMessages = new Map<string, SessionMessage[]>();
  // Match the seeded session's image reference. Only the owning session
  // can read these bytes, even when another session knows the media ID.
  const mediaBytes = new Map<string, string>([
    [
      "med_01J9X9MEDIA00000000000001",
      "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR42mP8/x8AAwMCAO+sL9kAAAAASUVORK5CYII=",
    ],
  ]);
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
  const mockTerminals = new Map<string, { cwd: string; line: string; prompt: string }>();
  const pendingSideTurns = new Map<string, { id: string; cancel: () => void }>();
  const mockSideChats = new Map<string, SavedSideChat>();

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

  function emitTerminalOutput(id: string, text: string): void {
    const bytes = new TextEncoder().encode(text);
    const encoded = btoa(Array.from(bytes, (byte) => String.fromCharCode(byte)).join(""));
    emitNotification("terminal.output", { terminal_id: id, data_base64: encoded });
  }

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
    host: summary.host,
    connector_id: summary.connector_id,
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
  seedInitialSessions(sessions, sessionSources, sessionMessages, getOrInitContext);

  function handleSendTurn(
    idx: number,
    params: Record<string, unknown>,
    id: number | string | null,
  ): string {
    const text = typeof params.text === "string" ? params.text.trim() : "";
    const attachments = Array.isArray(params.attachments)
      ? (params.attachments as SessionSendAttachment[])
      : [];
    const summary = sessions[idx];
    const edit = params.edit as { message_id?: string; retained_media_ids?: string[] } | undefined;
    let transcript = sessionMessages.get(summary.id) ?? [];
    const retained: ContentBlock[] = [];
    if (edit) {
      if (activeTurns.has(summary.id))
        return errReply(id, -32602, "Finish the active turn before editing");
      const index = transcript.findIndex(
        (message) =>
          message.id === edit.message_id && message.role === "user" && message.kind === "message",
      );
      if (index < 0) return errReply(id, -32602, "Prompt to edit no longer exists");
      const ids = new Set(edit.retained_media_ids ?? []);
      retained.push(
        ...transcript[index].content.filter(
          (block) => block.type === "media_ref" && ids.has(block.media_id),
        ),
      );
      if (ids.size !== retained.length) return errReply(id, -32602, "Unknown retained attachment");
      let cutoff = index;
      while (cutoff > 0 && transcript[cutoff - 1].kind === "turn_timestamp") cutoff--;
      transcript = transcript.slice(0, cutoff);
    }
    if (!text && attachments.length === 0 && retained.length === 0) {
      return errReply(id, -32602, "session.send requires non-empty text or attachments");
    }

    cancelActiveTurn(summary.id);
    const now = new Date().toISOString();

    const userBlocks: ContentBlock[] = [];
    if (text) userBlocks.push({ type: "text", text });
    userBlocks.push(...retained);
    for (const att of attachments) {
      const mediaId = `med_${seq++}`;
      if (att.data_base64) mediaBytes.set(mediaId, att.data_base64);
      userBlocks.push({
        type: "media_ref",
        media_id: mediaId,
        mime_type: att.mime_type || "application/octet-stream",
        filename: att.filename || "attachment",
        size_bytes: att.size_bytes || 0,
      });
    }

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
        setTimeout(() => {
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
      const tool = isOob ? "read_file" : "run_command";
      const path = isOob ? "C:\\ExternalProject\\config.json" : "D:\\Operon";
      pendingApprovals.set(reqId, { sessionId, tool, callId, model: selectedModel, path });
      turnState.timers.push(
        setTimeout(() => {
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
                  reason: "Path is outside allowed_directories",
                  args_json: JSON.stringify({ path }),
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
    const toolName = summary.mode === "research" ? "web_search" : "read_file";
    const toolInput: Record<string, unknown> =
      summary.mode === "research"
        ? { query: text || "Operon", max_results: 3 }
        : { path: "apps/ui/src/ts/app.ts" };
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

    // Mock callbacks beget completion events that callers await, including in Node tests.
    turnState.timers.push(
      setTimeout(() => {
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
      setTimeout(() => {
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
      setTimeout(() => {
        if (turnState.cancelled) return;
        emitSessionEvent(sessionId, { type: "TextDelta", text: replyText.slice(half) });
      }, 120),
      setTimeout(() => {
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
  ): string | Promise<string> {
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
            has_connectors: host !== "mobile",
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

      case "session.media_delete": {
        const idx = findSessionIdx(params.session_id);
        if (idx === -1) return errReply(id, -32602, "Unknown session");
        const sessionId = sessions[idx].id;
        if (activeTurns.has(sessionId))
          return errReply(id, -32602, "Finish the active turn before removing media");
        const messages = sessionMessages.get(sessionId) ?? [];
        const mediaId = typeof params.media_id === "string" ? params.media_id : "";
        if (!/^med_[A-Za-z0-9_]+$/.test(mediaId)) return errReply(id, -32602, "Invalid attachment");
        for (const message of messages) {
          message.content = message.content.filter(
            (block) => block.type !== "media_ref" || block.media_id !== mediaId,
          );
        }
        if (
          ![...sessionMessages.values()].some((transcript) =>
            transcript.some((message) =>
              message.content.some(
                (block) => block.type === "media_ref" && block.media_id === mediaId,
              ),
            ),
          )
        ) {
          mediaBytes.delete(mediaId);
        }
        return okReply(id, { ok: true });
      }

      case "session.media_read":
      case "viewer.media": {
        const idx = findSessionIdx(params.session_id);
        if (idx === -1) return errReply(id, -32602, "Unknown session");
        const ref = sessionMessages
          .get(sessions[idx].id)
          ?.flatMap((msg) => msg.content)
          .find((block) => block.type === "media_ref" && block.media_id === params.media_id);
        if (ref?.type !== "media_ref") return errReply(id, -32602, "Unknown attachment");
        const bytes = mediaBytes.get(ref.media_id);
        if (!bytes) return errReply(id, -32602, "Attachment unavailable");
        return okReply(id, { mime_type: ref.mime_type, data_base64: bytes });
      }

      case "shell.notify":
        return okReply(id, { ok: true });

      case "updater.status":
      case "updater.check":
        return okReply(id, {
          status: "up-to-date",
          currentVersion: "0.1.0",
          availableVersion: null,
          releaseUrl: null,
          sha256Verified: false,
          errorMessage: null,
          arch: "x86_64",
          installKind: "portable",
        });

      case "updater.restart":
        return okReply(id, { ok: true });

      case "shell.open_browser":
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
        return okReply(id, {
          ok: true,
          synced_at: new Date().toISOString(),
          uploaded: 1,
          downloaded: 0,
          conflicts: 0,
          deleted: 0,
        });

      case "remote.devices":
        return okReply(id, {
          devices:
            host === "mobile"
              ? [
                  {
                    device_id: "dev_desktop_01",
                    peer_key: "dev_desktop_01_desktop",
                    name: "Workstation",
                    host: "desktop",
                    workspace_dir: "D:\\Operon",
                    online: true,
                    last_seen_ms: Date.now(),
                  },
                  {
                    device_id: "dev_vscode_02",
                    peer_key: "dev_vscode_02_vscode",
                    name: "Laptop VS Code",
                    host: "vscode",
                    workspace_dir: "D:\\Projects\\api",
                    online: false,
                    last_seen_ms: Date.now() - 360_000,
                  },
                  {
                    device_id: "dev_chrome_03",
                    peer_key: "dev_chrome_03_chrome",
                    name: "Workstation Chrome",
                    host: "chrome",
                    workspace_dir: null,
                    online: true,
                    last_seen_ms: Date.now(),
                  },
                ]
              : [],
        });

      case "remote.status":
        return okReply(id, {
          connected: connectedRemoteId !== null,
          device_id: connectedRemoteId,
          device:
            connectedRemoteId === "dev_desktop_01"
              ? {
                  device_id: "dev_desktop_01",
                  peer_key: "dev_desktop_01_desktop",
                  name: "Workstation",
                  host: "desktop",
                  workspace_dir: "D:\\Operon",
                  online: true,
                }
              : null,
          transport: "webrtc",
          p2p_configured: true,
        });

      case "remote.connect": {
        const deviceId = typeof params.device_id === "string" ? params.device_id.trim() : "";
        if (!deviceId) return errReply(id, -32602, "Invalid device_id for remote.connect");
        const baseId = deviceId.replace(/_(desktop|vscode|chrome)$/, "");
        connectedRemoteId = baseId;
        const device = {
          device_id: baseId,
          peer_key: deviceId,
          name: "Workstation",
          host: "desktop" as const,
          workspace_dir: "D:\\Operon",
          online: true,
        };
        return okReply(id, { connected: true, device_id: connectedRemoteId, device });
      }

      case "remote.disconnect":
        connectedRemoteId = null;
        return okReply(id, { connected: false, device_id: null });

      case "remote.request_ui_snapshot":
        return okReply(id, { state: null });

      case "remote.ui_sync":
        return okReply(id, { ok: true });

      case "remote.live_event":
        return okReply(id, { ok: true });

      case "remote.host_info":
        return okReply(id, {
          device_id: "dev_desktop_01",
          peer_key: "dev_desktop_01_desktop",
          name: "Workstation",
          host: "desktop",
          os: "windows",
          version: "0.1.0",
          workspace_dir: "D:\\Operon",
        });

      case "provider.list":
        return okReply(id, {
          providers: providersCatalog.map((p) => ({
            ...p,
            models: p.models.map((m) => ({ ...m })),
          })),
          defaults: { ...providerDefaults },
        });

      case "workspace.allow_directory": {
        const workspaceDir =
          typeof params.workspace_dir === "string" ? params.workspace_dir.trim() : "";
        if (!workspaceDir) {
          return errReply(
            id,
            -32602,
            "workspace.allow_directory requires a non-empty workspace_dir",
          );
        }
        settingsStore.addOwnerAllowedDirectory(workspaceDir);
        return okReply(id, {
          ok: true,
          allowed_directories: settingsStore.getAllowedDirectories(),
        });
      }

      case "workspace.branches":
      case "workspace.checkout": {
        const workspaceDir =
          typeof params.workspace_dir === "string" ? params.workspace_dir.trim() : "";
        if (!workspaceDir) return errReply(id, -32602, "Invalid workspace_dir");
        const entry = workspaceBranches.get(workspaceDir);
        if (method === "workspace.checkout") {
          const branch = typeof params.branch === "string" ? params.branch.trim() : "";
          if (!branch) return errReply(id, -32602, "Invalid params for workspace.checkout");
          const target = entry ?? { current: branch, branches: [branch] };
          if (!entry) workspaceBranches.set(workspaceDir, target);
          if (!target.branches.includes(branch)) target.branches.push(branch);
          target.current = branch;
          return okReply(id, { workspace_dir: workspaceDir, current_branch: target.current });
        }
        if (!entry) {
          return okReply(id, {
            workspace_dir: workspaceDir,
            is_git_repo: false,
            current_branch: null,
            branches: [],
          });
        }
        return okReply(id, {
          workspace_dir: workspaceDir,
          is_git_repo: true,
          current_branch: entry.current,
          branches: [...entry.branches],
        });
      }

      case "session.list": {
        const modeFilter = typeof params.mode === "string" ? params.mode : null;
        const query = typeof params.query === "string" ? params.query.trim().toLowerCase() : "";
        const filtered = sessions.filter((item) => {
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
        const effectiveHost = typed.host ?? host;
        const workspaceDir = mode === "research" ? null : typed.workspace_dir?.trim() || null;
        if (effectiveHost === "vscode" && mode === "work" && workspaceDir) {
          settingsStore.addOwnerAllowedDirectory(workspaceDir);
        }
        const now = new Date().toISOString();
        const session: SessionSummary = {
          id: nextId(mode === "research" ? "res" : "wrk"),
          mode,
          connector_id: null,
          title: typed.title?.trim() || (mode === "research" ? "New Research" : "New Conversation"),
          host: effectiveHost,
          workspace_dir: workspaceDir,
          created_at: now,
          updated_at: now,
          message_count: 0,
          pinned: false,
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

      case "session.compact": {
        const idx = findSessionIdx(params.session_id);
        if (idx === -1) {
          return errReply(id, -32602, "Invalid session_id for session.compact");
        }
        const session = sessions[idx];
        const ctx = sessionContexts.get(session.id) ?? defaultContextForMode(session.mode, false);
        sessionContexts.set(session.id, ctx);
        const instructions =
          typeof params.instructions === "string" ? params.instructions.trim() : "";
        const tokensBefore = Math.max(ctx.last_input_tokens, 4000);
        const tokensAfter = Math.max(600, Math.round(tokensBefore * 0.25));
        const turnState = { cancelled: false, timers: [] as ReturnType<typeof setTimeout>[] };
        cancelActiveTurn(session.id);
        activeTurns.set(session.id, turnState);
        emitSessionEvent(session.id, { type: "CompactionStarted", tokens_before: tokensBefore });
        turnState.timers.push(
          setTimeout(() => {
            if (turnState.cancelled) return;
            ctx.last_input_tokens = tokensAfter;
            const summary = instructions
              ? `Compacted conversation context (focus: ${instructions}).`
              : "Compacted conversation context into a concise continuation checkpoint.";
            emitSessionEvent(session.id, {
              type: "CompactionOccurred",
              tokens_before: tokensBefore,
              tokens_after: tokensAfter,
              active_from_message_index: ctx.active_from_message_index,
              summary,
            });
            emitSessionEvent(session.id, {
              type: "TokenUsageUpdated",
              input_tokens: tokensAfter,
              output_tokens: 0,
              context_window_limit: ctx.context_window_limit,
            });
            emitSessionEvent(session.id, { type: "Done" });
            activeTurns.delete(session.id);
          }, 120),
        );
        return okReply(id, { accepted: true });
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
          setTimeout(() => {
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
          setTimeout(() => {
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

      case "shell.open_file":
      case "shell.open_diff":
        return okReply(id, { ok: true });
      case "viewer.list_directory":
      case "viewer.read_file":
      case "viewer.save_file":
      case "viewer.agent_changes":
      case "viewer.git_changes":
      case "viewer.agent_diff":
      case "viewer.git_diff": {
        // Keep listing, disk reads, and both diff scopes consistent in browser previews.
        const files = viewerFiles;
        const path = String(params.path ?? "");
        if (method === "viewer.list_directory") {
          const prefix = path ? path + "/" : "";
          const entries = new Map<string, string>();
          for (const key of Object.keys(files)) {
            if (!key.startsWith(prefix)) continue;
            const parts = key.slice(prefix.length).split("/");
            entries.set(prefix + parts[0], parts.length > 1 ? "directory" : "file");
          }
          return okReply(id, {
            entries: Array.from(entries, ([path, kind]) => ({ path, kind })).sort(
              (a, b) => a.kind.localeCompare(b.kind) || a.path.localeCompare(b.path),
            ),
            next_offset: null,
          });
        }
        if (method === "viewer.git_changes")
          return okReply(id, {
            commit_branch: "main",
            files: Object.keys(files)
              .filter(
                (path) =>
                  files[path] !== viewerHead[path] ||
                  (path === stagedPath && stagedText !== undefined),
              )
              .map((path) => ({
                path,
                status: Object.hasOwn(viewerHead, path) ? "modified" : "untracked",
                staged: path === stagedPath && stagedText !== undefined,
              })),
          });
        if (method === "viewer.agent_changes")
          return okReply(id, {
            files: Object.keys(files)
              .slice(0, 2)
              .map((path) => ({ path, status: "modified" })),
          });
        if (!Object.hasOwn(files, path)) return errReply(id, -32602, "File unavailable in preview");
        const revision = viewerRevisions.get(path) ?? "mock-original";
        if (method === "viewer.read_file")
          return okReply(id, { path, absolute_path: path, text: files[path], revision });
        if (method === "viewer.save_file") {
          if (params.revision !== revision || typeof params.text !== "string")
            return errReply(id, -32602, "File changed on disk or save text is missing");
          const nextRevision = `mock-${seq++}`;
          viewerRevisions.set(path, nextRevision);
          files[path] = params.text;
          return okReply(id, { revision: nextRevision });
        }
        if (method === "viewer.git_diff") {
          const before = viewerHead[path] ?? "";
          const index = path === stagedPath ? (stagedText ?? before) : before;
          return okReply(id, {
            sections: [
              { title: "Staged", before, after: index },
              { title: "Unstaged", before: index, after: files[path] },
            ].filter((section) => section.before !== section.after),
          });
        }
        return okReply(id, {
          sections: [
            {
              title: "Agent edits",
              before: path.endsWith("atomic.rs") ? "pub fn write_atomic() {}" : "",
              after: files[path],
            },
          ],
        });
      }
      case "workspace.list_entries": {
        const kind = typeof params.kind === "string" ? params.kind : "files";
        const query = typeof params.query === "string" ? params.query.trim().toLowerCase() : "";
        const mockMap: Record<string, Array<{ path: string; kind: string }>> = {
          files: [
            { path: "src/main.rs", kind: "file" },
            { path: "src/lib.rs", kind: "file" },
            { path: "Cargo.toml", kind: "file" },
            { path: "README.md", kind: "file" },
            { path: "apps/ui/src/ts/app.ts", kind: "file" },
          ],
          directories: [
            { path: "src", kind: "directory" },
            { path: "apps/ui", kind: "directory" },
            { path: "crates/operon-rs", kind: "directory" },
            { path: "docs", kind: "directory" },
          ],
          rules: [
            { path: "AGENTS.md", kind: "rule" },
            { path: "SOUL.md", kind: "rule" },
          ],
        };
        const list = (mockMap[kind] ?? []).filter(
          (entry) => !query || entry.path.toLowerCase().includes(query),
        );
        return okReply(id, { entries: list });
      }

      case "voice.start": {
        return okReply(id, {
          supported: true,
          engine: "mock_voice",
        });
      }

      case "voice.stop": {
        return okReply(id, { stopped: true });
      }

      case "terminal.read_recent": {
        return okReply(id, {
          text: "$ cargo test --offline\ntest result: ok. 12 passed; 0 failed",
          lineCount: 2,
          shellIntegrationActive: true,
        });
      }

      case "terminal.spawn": {
        const terminalId = String(params.terminal_id ?? "");
        if (!terminalId || mockTerminals.has(terminalId)) {
          return errReply(id, -32602, "Expected a new terminal ID");
        }
        const workspaceDir =
          typeof params.workspace_dir === "string" && params.workspace_dir.trim()
            ? params.workspace_dir.trim()
            : "D:\\Operon";
        const isPosix = workspaceDir.startsWith("/") || workspaceDir.startsWith("~");
        const shell = isPosix ? "bash" : "powershell.exe";
        const prompt = isPosix ? `${workspaceDir} $ ` : `PS ${workspaceDir}> `;
        mockTerminals.set(terminalId, { cwd: workspaceDir, line: "", prompt });
        emitTerminalOutput(terminalId, `${shell} (mock)\r\n${prompt}`);
        return okReply(id, {
          terminal_id: terminalId,
          shell,
          cwd: workspaceDir,
        });
      }

      case "terminal.write": {
        const terminalId = String(params.terminal_id ?? "");
        const terminal = mockTerminals.get(terminalId);
        if (!terminal || typeof params.data !== "string")
          return errReply(id, -32602, "Terminal is closed");
        let output = "";
        for (const character of params.data) {
          if (character === "\r") {
            const command = terminal.line.trim();
            terminal.line = "";
            if (command === "exit") {
              emitTerminalOutput(terminalId, output + "\r\n");
              mockTerminals.delete(terminalId);
              emitNotification("terminal.exit", { terminal_id: terminalId, exit_code: 0 });
              return okReply(id, { ok: true });
            }
            if (command === "clear" || command === "cls") output += "\u001b[2J\u001b[H";
            else {
              let result = "";
              if (command === "pwd") result = terminal.cwd;
              else if (/^echo\s+/i.test(command)) result = command.replace(/^echo\s+/i, "");
              else if (command) result = `[mock] ${command}`;
              output += "\r\n" + (result ? result + "\r\n" : "");
            }
            output += terminal.prompt;
          } else if (character === "\u0003") {
            terminal.line = "";
            output += `^C\r\n${terminal.prompt}`;
          } else if (character === "\u007f" && terminal.line) {
            terminal.line = terminal.line.slice(0, -1);
            output += "\b \b";
          } else if (character >= " " && character !== "\u007f") {
            terminal.line += character;
            output += character;
          }
        }
        if (output) emitTerminalOutput(terminalId, output);
        return okReply(id, { ok: true });
      }

      case "terminal.resize":
        return mockTerminals.has(String(params.terminal_id))
          ? okReply(id, { ok: true })
          : errReply(id, -32602, "Terminal is closed");

      case "terminal.close":
        mockTerminals.delete(String(params.terminal_id));
        return okReply(id, { ok: true });

      case "side_chat.list":
        return okReply(id, {
          chats: [...mockSideChats.values()].map(({ turns, ...summary }) => summary),
        });
      case "side_chat.get": {
        const chat = mockSideChats.get(String(params.thread_id));
        return chat ? okReply(id, { chat }) : errReply(id, -32602, "Side Chat not found");
      }
      case "side_chat.delete": {
        const threadId = String(params.thread_id);
        pendingSideTurns.get(threadId)?.cancel();
        return okReply(id, { ok: mockSideChats.delete(threadId) });
      }
      case "side_chat.cancel": {
        const thread = pendingSideTurns.get(String(params.thread_id));
        const matched = Boolean(thread && thread.id === params.turn_id);
        if (matched) thread?.cancel();
        return okReply(id, { ok: matched });
      }

      case "side_chat.send": {
        const threadId = String(params.thread_id ?? "");
        const turnId = String(params.turn_id ?? "");
        const prompt = typeof params.prompt === "string" ? params.prompt.trim() : "";
        if (!threadId || !turnId || !prompt || pendingSideTurns.has(threadId)) {
          return errReply(id, -32602, "Invalid or busy Side Question thread");
        }
        const cleanLower = prompt.toLowerCase();
        const isGreeting = /^(hi|hello|hey|yo|good\s+(morning|afternoon|evening))[\s!?.]*$/i.test(
          cleanLower,
        );
        const title = isGreeting
          ? "General Greeting"
          : prompt.length > 36
            ? `${prompt.slice(0, 33).trimEnd()}...`
            : prompt || "Side Question";
        const responseMarkdown = isGreeting
          ? "Hello! Ask any side question here without interrupting your main conversation."
          : `Here is a quick side note regarding **${title}**:\n\n- Mock Side Question response via \`side_chat.send\`.`;
        const chat =
          mockSideChats.get(threadId) ??
          ({
            thread_id: threadId,
            session_id: typeof params.session_id === "string" ? params.session_id : null,
            mode: params.mode === "research" ? "research" : "work",
            title: title[0].toUpperCase() + title.slice(1),
            updated_at_ms: Date.now(),
            turns: [],
          } satisfies SavedSideChat);
        const turn: SavedSideChat["turns"][number] = {
          turn_id: turnId,
          prompt,
          response_markdown: "",
          thinking: "",
          status: "cancelled",
          created_at_ms: Date.now(),
        };
        chat.turns.push(turn);
        chat.updated_at_ms = Date.now();
        mockSideChats.set(threadId, chat);
        return new Promise((resolve) => {
          const thinkingTimer = setTimeout(() => {
            turn.thinking = "Considering the side question.";
            emitNotification("side_chat.delta", {
              thread_id: threadId,
              turn_id: turnId,
              kind: "thinking",
              delta: turn.thinking,
            });
          }, 25);
          const textTimer = setTimeout(() => {
            turn.response_markdown = responseMarkdown.slice(0, 30);
            emitNotification("side_chat.delta", {
              thread_id: threadId,
              turn_id: turnId,
              kind: "text",
              delta: turn.response_markdown,
            });
          }, 85);
          const timer = setTimeout(() => {
            pendingSideTurns.delete(threadId);
            emitNotification("side_chat.delta", {
              thread_id: threadId,
              turn_id: turnId,
              kind: "text",
              delta: responseMarkdown.slice(30),
            });
            turn.response_markdown = responseMarkdown;
            turn.status = "completed";
            resolve(okReply(id, { response_markdown: responseMarkdown, cancelled: false }));
          }, 180);
          pendingSideTurns.set(threadId, {
            id: turnId,
            cancel: () => {
              clearTimeout(thinkingTimer);
              clearTimeout(textTimer);
              clearTimeout(timer);
              pendingSideTurns.delete(threadId);
              resolve(okReply(id, { response_markdown: "", cancelled: true }));
            },
          });
        });
      }

      case "viewer.git_commit": {
        if (
          params.branch !== "main" ||
          typeof params.message !== "string" ||
          !params.message.trim()
        )
          return errReply(id, -32602, "Expected the current branch and a commit message");
        if (params.include_unstaged) Object.assign(viewerHead, viewerFiles);
        else if (stagedText !== undefined) viewerHead[stagedPath] = stagedText;
        else return errReply(id, -32602, "No staged changes");
        stagedText = undefined;
        return okReply(id, {
          ok: true,
          commit_sha: "mock1a2b",
          branch: "main",
          summary: "Committed on main (mock1a2b).",
        });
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
