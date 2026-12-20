/**
 * Static session fixtures, provider catalog defaults, and validation constants
 * used by the `?mock=1` in-memory JSON-RPC transport (`mockTransport.ts`).
 *
 * Why this lives in its own module:
 * - Keeps `mockTransport.ts` focused on request routing and streaming simulation
 *   while remaining well under ~1,000 lines per `AGENTS.md`.
 * - Centralizes spec-exact seed payloads from `docs/UI-ARCHITECTURE-AND-MOCKING.md`
 *   so unit tests and `?mock=1` previews start from identical deterministic state.
 */

import type {
  GoogleAccountProfile,
  ProviderInfo,
  ProviderListDefaults,
  SessionContextState,
  SessionMessage,
  SessionMode,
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
  openedTargets: Array<{
    target: "vscode" | "antigravity" | "explorer" | "terminal";
    path: string;
  }>;
}

/** Allowed targets for the `shell.open_in` RPC method. */
export const VALID_OPEN_TARGETS: ReadonlySet<string> = new Set([
  "vscode",
  "antigravity",
  "explorer",
  "terminal",
]);

/** Allowed decision strings for the `approval.respond` RPC method. */
export const VALID_APPROVAL_DECISIONS: ReadonlySet<string> = new Set([
  "allow",
  "deny",
  "allow_once",
  "allow_and_add",
]);

/** Default provider/model pairs used by Research and Work sessions on boot. */
export const DEFAULT_PROVIDER_MODELS: ProviderListDefaults = {
  research_provider: "gemini",
  research_model: "gemini-2.5-pro",
  work_provider: "gemini",
  work_model: "gemini-4-hydrogen",
};

/** Built-in mock provider list returned by `provider.list`. */
export const PROVIDERS_CATALOG: readonly ProviderInfo[] = [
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

/**
 * CSP-safe inline monochrome avatar (`data:image/svg+xml`) so `img-src 'self' data:`
 * never triggers Content Security Policy violations in WebViews or MV3 extensions.
 */
export const MOCK_GOOGLE_ACCOUNT: GoogleAccountProfile = {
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

/**
 * Builds the default `~/.operon/index.json` session manifest for `?mock=1` tests.
 * Covers all four canonical session shapes: AI Research (`res_`), Project Work (`wrk_`),
 * standalone Work (`wrk_`), and allowlisted MCP Connector (`chn_`).
 */
export function createInitialManifest(): SessionSummary[] {
  return [
    {
      id: "res_01J9X8K2M4N6P8Q0R2S4T6V8W0",
      mode: "research",
      connector_id: null,
      title: "Rust Tauri v2 Android IPC Benchmarks",
      host: "mobile",
      workspace_dir: null,
      created_at: "2026-12-01T15:10:00Z",
      updated_at: "2026-12-01T15:14:22Z",
      message_count: 2,
      pinned: true,
      content_hash: "sha256:9f86d081884c7d659a2feaa0c55ad015",
    },
    {
      id: "wrk_01J9X9A1B2C3D4E5F6G7H8J9K0",
      mode: "work",
      connector_id: null,
      title: "Implement operon-rs storage layer",
      host: "desktop",
      workspace_dir: "D:\\Operon",
      created_at: "2026-12-01T16:00:00Z",
      updated_at: "2026-12-01T16:30:00Z",
      message_count: 2,
      pinned: true,
      content_hash: "sha256:4a44dc15364204a80fe80e9039455cc1",
    },
    {
      id: "wrk_01J9X9B1B2C3D4E5F6G7H8J9K1",
      mode: "work",
      connector_id: null,
      title: "Draft weekly release checklist",
      host: "desktop",
      workspace_dir: null,
      created_at: "2026-12-02T14:00:00Z",
      updated_at: "2026-12-02T14:22:00Z",
      message_count: 2,
      pinned: false,
      content_hash: "sha256:6b21cc15364204a80fe80e9039455dd3",
    },
    {
      id: "chn_01J9XA00000000000000000001",
      mode: "work",
      connector_id: "mcp_telegram",
      title: "Mobile Check-in (Telegram)",
      host: null,
      workspace_dir: "~/.operon/workspace",
      created_at: "2026-12-02T09:00:00Z",
      updated_at: "2026-12-02T09:12:00Z",
      message_count: 2,
      pinned: false,
      content_hash: "sha256:2c26b46b68ffc68ff99b453c1d304134",
    },
  ];
}

/**
 * Returns default token-budget context metadata for a mock session.
 */
export function defaultContextForMode(mode: SessionMode, seeded = false): SessionContextState {
  return {
    context_window_limit: mode === "research" ? 1000000 : 200000,
    last_input_tokens: seeded ? (mode === "research" ? 14280 : 18420) : 0,
    compaction_threshold_ratio: 0.95,
    active_from_message_index: 0,
  };
}

/**
 * Populates initial transcripts and AI Research source lists for each seeded
 * session in `sessions`, matching `docs/UI-ARCHITECTURE-AND-MOCKING.md` §4.2.1.
 */
export function seedInitialSessions(
  sessions: readonly SessionSummary[],
  sessionSources: Map<string, SourceEntry[]>,
  sessionMessages: Map<string, SessionMessage[]>,
  getOrInitContext: (summary: SessionSummary) => SessionContextState,
): void {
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
    if (summary.id === "wrk_01J9X9A1B2C3D4E5F6G7H8J9K0") {
      sessionMessages.set(summary.id, [
        {
          id: `msg_${summary.id}_1`,
          role: "user",
          kind: "message",
          timestamp: summary.created_at,
          content: [
            { type: "text", text: summary.title },
            {
              type: "media_ref",
              media_id: "med_01J9X9MEDIA00000000000001",
              mime_type: "image/png",
              filename: "architecture-wireframe.png",
              size_bytes: 48200,
            },
          ],
        },
        {
          id: `msg_${summary.id}_2`,
          role: "assistant",
          kind: "message",
          timestamp: summary.updated_at,
          provider: "gemini",
          model: DEFAULT_PROVIDER_MODELS.work_model,
          feedback: null,
          feedback_updated_at: null,
          work_spans: [
            {
              id: `span_${summary.id}_1`,
              started_at: summary.created_at,
              ended_at: summary.updated_at,
              duration_ms: 4200,
              before_content_index: 4,
            },
          ],
          content: [
            {
              type: "tool_use",
              id: "call_mock_plan_1",
              name: "create_plan",
              input: {
                title: "Implementation Plan",
                path: ".operon/PLAN.md",
                content:
                  "# Storage Layer Plan\n\n- Implement atomic file writer\n- Add config schema validation",
              },
            },
            {
              type: "tool_use",
              id: "call_mock_edit_1",
              name: "edit_file",
              input: {
                path: "crates/operon-rs/src/config/atomic.rs",
                edits: [
                  {
                    old_string: "pub fn write_atomic() {}",
                    new_string:
                      "pub async fn write_atomic(path: &Path, bytes: &[u8]) -> Result<()> {\n    Ok(())\n}",
                  },
                ],
              },
            },
            {
              type: "tool_use",
              id: "call_mock_cmd_1",
              name: "run_command",
              input: {
                command: "cargo test -p operon-rs config::atomic",
              },
            },
            {
              type: "tool_use",
              id: "call_mock_summary_1",
              name: "write_file",
              input: {
                path: ".operon/SUMMARY.md",
                content: "# Walkthrough\n\nImplemented atomic writes and verified unit tests.",
              },
            },
            {
              type: "text",
              text: `Ready to work on **${summary.title}**.`,
            },
          ],
        },
        {
          id: `msg_${summary.id}_3`,
          role: "tool",
          kind: "tool_result",
          timestamp: summary.updated_at,
          content: [
            {
              type: "tool_result",
              tool_use_id: "call_mock_plan_1",
              name: "create_plan",
              content: "Created .operon/PLAN.md",
              is_error: false,
              duration_ms: 45,
            },
            {
              type: "tool_result",
              tool_use_id: "call_mock_edit_1",
              name: "edit_file",
              content: "Updated crates/operon-rs/src/config/atomic.rs",
              is_error: false,
              duration_ms: 82,
            },
            {
              type: "tool_result",
              tool_use_id: "call_mock_cmd_1",
              name: "run_command",
              content: "test result: ok. 4 passed; 0 failed",
              is_error: false,
              duration_ms: 1240,
            },
            {
              type: "tool_result",
              tool_use_id: "call_mock_summary_1",
              name: "write_file",
              content: "Created .operon/SUMMARY.md",
              is_error: false,
              duration_ms: 30,
            },
          ],
        },
      ]);
      continue;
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
}
