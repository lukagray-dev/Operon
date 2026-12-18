# Operon Storage, Workspace & Memory Specification

This document defines the canonical local filesystem layout, JSON/Markdown configuration schemas, workspace isolation rules, session storage structure, memory sandboxing, and cross-device synchronization architecture inside `~/.operon/`. It serves as the single source of truth for `crates/operon-rs`.

## **Canonical Directory Tree (`~/.operon/`)**

All Operon configuration, persistent memory, default workspace files, and session histories live under `~/.operon/` (resolved via `dirs::home_dir().join(".operon")` on Windows, macOS, and Linux, or the app-private data directory on Android/iOS).

```text
~/.operon/
├── index.json                                      # Lightweight global session manifest for fast sidebar rendering & sync diffing
├── config/
│   ├── profile.json                                # Google OAuth user metadata, plain-JSON BYOK API keys, model defaults & autofill data
│   ├── config.json                                 # App preferences (UI fonts, default workspace path, sync flags)
│   ├── permissions.json                            # Tool permissions & directory allowlists (see PERMISSION-and-TOOLS.md)
│   ├── mcp.json                                    # Unified MCP connector definitions (stdio/HTTP + optional inbound allowlist)
│   └── cron.json                                   # Scheduled jobs, heartbeats, intervals, and execution state (`last_run_at`)
├── memory/                                         # Persistent agent memory store (`memory_*` tools only)
│   ├── SOUL.md                                     # Agent persona, tone, and behavioral rules
│   ├── MEMORY.md                                   # Core cross-session persistent facts & preferences
│   └── <topic>.md                                  # Arbitrary topic/daily Markdown notes created via `memory_write` / `memory_edit`
├── workspace/                                      # Default local working directory for non-project Work sessions (local-only, never synced)
└── sessions/
    ├── research/                                   # AI Research sessions (synced across all surfaces)
    │   └── <research-session-id>/                  # Dedicated directory per research session
    │       ├── <research-session-id>.json          # Full research thread, inline citations, source previews & metadata
    │       └── <media-id>.media                    # User-uploaded images/attachments referenced by the research session
    ├── work/                                       # Operon Work autonomous agent sessions from local/remote UI surfaces
    │   └── <session-id>/                           # Dedicated directory per Work session
    │       ├── <session-id>.json                   # Main session conversation history, tool logs, todos & metadata
    │       ├── <subagent-session-id>.json          # Isolated subagent execution logs spawned via `subagent` tool
    │       └── <media-id>.media                    # Uploaded screenshots, images, or binary attachments
    └── connectors/                                 # Allowlisted inbound sessions originating from prebuilt MCP connectors
        └── <connector-id>/
            └── <session-id>/                       # Dedicated session bundle (`<session-id>.json`, `<subagent>.json`, `.media`)
```

## **First-Boot Initialization & Bootstrap Rules**

When `operon-rs` initializes `~/.operon/` on first launch (or when any required directory/file is missing), it executes an idempotent bootstrap routine using atomic file writes:

1. **Directory Creation:** Creates `~/.operon/`, `config/`, `memory/`, `workspace/`, `sessions/research/`, `sessions/work/`, and `sessions/connectors/`.
2. **Default Config Files:** Writes default JSON structures for `index.json`, `config/profile.json`, `config/config.json`, `config/permissions.json`, `config/mcp.json`, and `config/cron.json` if absent.
3. **Default Workspace Allowlist:**
   * Pre-populates `allowed_directories` in `config/permissions.json` with the portable tilde path `"~/.operon/workspace"` (matching `workspace.default_dir` in `config/config.json`; expanded and canonicalized at runtime for cross-OS sync safety) so non-project Work sessions work out of the box without prompting.
4. **Default Memory Templates:** Bootstraps starter `SOUL.md` and `MEMORY.md` files inside `~/.operon/memory/` if missing:
   * `memory/SOUL.md` — Defines the direct, capable personal assistant persona.
   * `memory/MEMORY.md` — Initialized with clean Markdown headers ready for `memory_write` and `memory_edit`.

## **Configuration Schemas (`~/.operon/config/` & `index.json`)**

All JSON files use `"version": 1` for forward-compatible migrations and are serialized cleanly via `serde_json` without comments. *(See `docs/SYSTEM-PROMPT-AND-SESSIONS.md` for the canonical `<session-id>.json`, `initial_snapshot`, compaction, and rollback schemas.)*

### `index.json` (Session Manifest)

Maintained in `~/.operon/index.json` so the UI left sidebar (`apps/ui/`) can render and filter hundreds of sessions in `< 2ms` without reading individual session directories, and so Google Drive sync can diff modified sessions by `content_hash`.

```json
{
  "version": 1,
  "updated_at": "2026-12-01T16:30:00Z",
  "sessions": [
    {
      "id": "res_01J9X8K2M4N6P8Q0R2S4T6V8W0",
      "mode": "research",
      "connector_id": null,
      "title": "Rust Tauri v2 Android IPC Benchmarks",
      "host": "mobile",
      "workspace_dir": null,
      "created_at": "2026-12-01T15:10:00Z",
      "updated_at": "2026-12-01T15:14:22Z",
      "message_count": 6,
      "pinned": false,
      "archived": false,
      "content_hash": "sha256:9f86d081884c7d659a2feaa0c55ad015..."
    },
    {
      "id": "wrk_01J9X9A1B2C3D4E5F6G7H8J9K0",
      "mode": "work",
      "connector_id": null,
      "title": "Implement operon-rs storage layer",
      "host": "vscode",
      "workspace_dir": "D:\\Operon",
      "created_at": "2026-12-01T16:00:00Z",
      "updated_at": "2026-12-01T16:30:00Z",
      "message_count": 14,
      "pinned": true,
      "archived": false,
      "content_hash": "sha256:4b227777d4dd1fc61c6f884f48641d02..."
    },
    {
      "id": "chn_01J9X9D5E6F7G8H9J0K1L2M3N4",
      "mode": "work",
      "connector_id": "mcp_telegram",
      "title": "Mobile Check-in (Telegram)",
      "host": null,
      "workspace_dir": "~/.operon/workspace",
      "created_at": "2026-12-01T16:40:00Z",
      "updated_at": "2026-12-01T16:45:10Z",
      "message_count": 4,
      "pinned": false,
      "archived": false,
      "content_hash": "sha256:88d4266fd4e6338d13b845fcf289579d..."
    }
  ]
}
```

* **`host` vs. `connector_id` & `mode` Invariant:** `host` strictly identifies the originating UI shell (`"mobile" | "desktop" | "vscode" | "chrome" | null`). Connector-originated sessions (`connector_id != null`, e.g., `"mcp_telegram"`) set `"host": null`, `"mode": "work"`, and use the `chn_<ULID>` ID prefix—preventing any overlap with UI hosts or `"mode": "research"` (`res_<ULID>`).

### `config/profile.json` (Identity, BYOK Keys & Autofill)

Synced via the user's private Google Drive `appDataFolder`. While the Google OAuth refresh token is kept locally in the OS Keychain / Android Keystore / iOS Keychain, BYOK API keys and autofill profiles are stored as plain JSON in `profile.json` for zero-friction cross-device availability.

```json
{
  "version": 1,
  "google_account": {
    "sub": "109876543210987654321",
    "email": "user@example.com",
    "name": "Operon User",
    "avatar_url": "https://lh3.googleusercontent.com/..."
  },
  "providers": {
    "openai": {
      "api_key": "sk-...",
      "base_url": "https://api.openai.com/v1",
      "enabled": true
    },
    "anthropic": {
      "api_key": "sk-ant-...",
      "base_url": "https://api.anthropic.com",
      "enabled": true
    },
    "gemini": {
      "api_key": "AIza...",
      "base_url": "https://generativelanguage.googleapis.com",
      "enabled": true
    },
    "openrouter": {
      "api_key": "sk-or-...",
      "base_url": "https://openrouter.ai/api/v1",
      "enabled": false
    }
  },
  "defaults": {
    "research_provider": "gemini",
    "research_model": "gemini-2.5-flash",
    "work_provider": "anthropic",
    "work_model": "claude-sonnet-4-5"
  },
  "autofill": {
    "full_name": "",
    "email": "",
    "phone": "",
    "location": "",
    "links": {
      "github": "",
      "linkedin": "",
      "portfolio": ""
    },
    "custom_fields": {}
  }
}
```

### `config/config.json` (Application & UI Preferences)

Stores user interface preferences (matching `docs/UI-PREFERANCES.md`), the default non-project workspace path, synchronization settings, and desktop/session behavior defaults.

```json
{
  "version": 1,
  "ui": {
    "mono_font": "KodeMono",
    "assistant_font": "Literata",
    "ui_font": "OpenSans",
    "code_block_theme": "github-dark",
    "show_line_numbers": true,
    "highlight_inline_code": true,
    "table_theme": "github-dark",
    "thinking_orb_style": "composing",
    "orb_speed_multiplier": 3.0,
    "show_live_orb": true
  },
  "workspace": {
    "default_dir": "~/.operon/workspace"
  },
  "sync": {
    "drive_enabled": true,
    "max_media_sync_bytes": 10485760
  },
  "behavior": {
    "autostart_enabled": false,
    "minimize_to_tray_enabled": false,
    "start_minimized": false,
    "close_button_action": 0,
    "global_auto_approve_default": false,
    "auto_scroll_stream": true,
    "notify_on_permission_request": true,
    "notify_on_response_complete": true,
    "auto_collapse_reasoning_tools": false,
    "auto_update_checks": true,
    "telemetry_enabled": false
  }
}
```

### `config/permissions.json` (Security & Directory Allowlists)

Follows the exact schema and three-state evaluation rules (`allow` / `ask` / `deny`) defined in `docs/PERMISSION-and-TOOLS.md`, located at `~/.operon/config/permissions.json`.

* **Cross-OS Path Resilience:** Because `permissions.json` syncs across Windows, macOS, Linux, Android, and iOS, `allowed_directories` may contain paths from multiple machines (e.g., `D:\Operon` alongside `/Users/alex/projects`). During evaluation, `operon-rs` **skips any entry whose root path does not exist on the current OS** while **preserving all entries verbatim when writing `permissions.json`** so paths from other synced devices are never erased.

### `config/mcp.json` (Unified MCP Connectors)

Stores all Model Context Protocol connector definitions (both outbound tool servers and optional inbound-capable prebuilt connectors such as Telegram/WhatsApp/Discord/Slack MCP servers). Operon does not ship hardcoded messaging channel SDKs—users connect any prebuilt MCP server here, and tool permissions live separately in `config/permissions.json`.

```json
{
  "version": 1,
  "servers": {
    "mcp_github": {
      "enabled": true,
      "transport": "stdio",
      "command": "npx",
      "args": ["-y", "@modelcontextprotocol/server-github"],
      "env": {
        "GITHUB_PERSONAL_ACCESS_TOKEN": "ghp_..."
      }
    },
    "mcp_calendar": {
      "enabled": false,
      "transport": "http",
      "url": "http://localhost:3333/mcp",
      "headers": {}
    },
    "mcp_telegram": {
      "enabled": false,
      "transport": "stdio",
      "command": "npx",
      "args": ["-y", "@modelcontextprotocol/server-telegram"],
      "env": {
        "TELEGRAM_BOT_TOKEN": "123456:ABC..."
      },
      "inbound": {
        "enabled": true,
        "allowlist": ["123456789"],
        "workspace_dir": "~/.operon/workspace"
      }
    }
  }
}
```

* **Inbound Allowlist Rule (Fail-Closed):** When a connected MCP server pushes an inbound message notification, `operon-rs` normalizes the sender identifier and checks `servers[connector_id].inbound`:
  * If `inbound` is absent or `inbound.enabled == false`, inbound notifications from that server are ignored.
  * If the normalized sender ID matches `inbound.allowlist`, `operon-rs` routes the message to `~/.operon/sessions/connectors/<connector-id>/<session-id>/` and executes the turn with the user's normal Work capabilities.
  * If no match is found (or `allowlist` is empty), the message is **silently dropped**—unlisted senders never create sessions or execute tools.

Connector bundles also contain `inbound.json` alongside the transcript. It binds the bundle to the bridge's exact conversation ID and records up to 256 recent message IDs for replay protection. Conversation IDs never become file or directory names. Connector forks omit this routing sidecar so future incoming messages continue to reach the original conversation. [Inbound messaging contract](MCP-CONNECTORS.md#inbound-messaging-connectors)

### `config/cron.json` (Scheduled Jobs & Heartbeats)

Stores recurring agent tasks and heartbeats separately from static app preferences so runtime execution timestamps do not churn `config.json`.

```json
{
  "version": 1,
  "jobs": [
    {
      "id": "cron_morning_brief",
      "name": "Morning Research & Inbox Brief",
      "enabled": true,
      "schedule": "0 8 * * *",
      "mode": "work",
      "prompt": "Check my calendar and summarize top AI engineering news.",
      "delivery": {
        "connector_id": "mcp_telegram",
        "target_id": "123456789"
      },
      "last_run_at": "2026-12-01T08:00:02Z",
      "last_status": "ok"
    }
  ]
}
```

* **Cron Session Storage & Delivery:** Each scheduled execution runs as an isolated Work session bundle under `~/.operon/sessions/work/wrk_<ULID>/` (`"mode": "work"`, `"host": null`, `"connector_id": null`), and dispatches its final output through `delivery.connector_id` / `delivery.target_id` if configured.

## **Workspace Management & Dynamic Directory Escalation**

### Work Session Workspace Resolution

1. **Non-Project Work Session:**
   * Triggered when starting a general Work session without opening a specific repository or folder (e.g., from Desktop home, Mobile Remote Cockpit, Chrome, or an allowlisted inbound MCP connector without a custom `inbound.workspace_dir`).
   * Defaults to `workspace.default_dir` in `config/config.json` (`~/.operon/workspace/` by default).
   * Because `~/.operon/workspace/` is pre-registered in `allowed_directories`, the agent can operate inside it immediately according to `fs_tools` rules.
2. **Project Work Session:**
   * Triggered when opening a specific project folder in **Operon Desktop** or opening a workspace folder in **Operon for VS Code** (or when an inbound connector specifies a custom `inbound.workspace_dir`).
   * The active `workspace_dir` is injected into the session's system prompt initial snapshot *(see `docs/SYSTEM-PROMPT-AND-SESSIONS.md`)* and persisted in `<session-id>.json`.

### Out-of-Bounds Directory Approval (`config/permissions.json` Step 2)

As specified in **Step 2 (`Directory Boundary Check`)** of `docs/PERMISSION-and-TOOLS.md`, `PermissionEvaluator` in `crates/operon-rs` enforces out-of-bounds directory handling whenever an `fs_tool` targets a path outside `allowed_directories`:

* Whenever the agent invokes an `fs_tool` targeting a directory outside `allowed_directories`, `operon-rs` suspends the tool call and dispatches a three-option out-of-bounds directory access prompt:
  1. **Allow & Add to Allowlist:** Canonicalizes the project/directory root, appends it to `allowed_directories` in `config/permissions.json`, and executes the tool (subject to Step 3 per-tool rules).
  2. **Allow Once:** Approves **strictly this single tool invocation** in memory without persisting to `config/permissions.json` and without caching for the session. If the model attempts to access the same out-of-bounds directory on a subsequent tool call, the user is prompted again.
  3. **Deny:** Blocks the tool call and returns a structured `PermissionDenied` message to the LLM.

## **Persistent Memory Architecture (`~/.operon/memory/`)**

Memory lives inside `~/.operon/memory/` and is accessed exclusively through dedicated `memory_*` tools (`memory_search`, `memory_read`, `memory_write`, `memory_edit`, `memory_list`, `memory_delete`).

### Path Isolation & Tool Enforcement

* **Root Resolution:** All `memory_*` tools resolve relative paths strictly against `~/.operon/memory/`.
* **Path Traversal Prevention:** `operon-rs` canonicalizes every `memory_*` target path and verifies `canonical_target.starts_with(memory_root)`. Any `..` escape attempt is rejected immediately.
* **Filesystem Tool Isolation:** Standard `fs_tools` (`read_files`, `write_file`, `edit_file`, `grep_search`, `view_media`, etc.) are **blocked from accessing `~/.operon/memory/`** unless explicitly added to `allowed_directories`. This prevents prompt-injected workspace files from reading or tampering with `SOUL.md` or `MEMORY.md` via filesystem tools.

### Shared Grep Engine for `memory_search`

Rather than maintaining a separate indexing or SQLite engine, `memory_search` reuses Operon's internal pure-Rust **`grep_search` engine** directly, scoped strictly to `~/.operon/memory/`:

1. Accepts the same text or regex query pattern and case-sensitivity options as `grep_search`.
2. Scans all `*.md` files inside `~/.operon/memory/` and returns matching file paths (relative to the memory root), line numbers, and surrounding context lines so the agent can follow up with `memory_read`, `memory_write`, or `memory_edit`.

## **Session Bundles (`~/.operon/sessions/`)**

Every session—across **Research**, **Work**, and **MCP Connectors**—is stored in its own dedicated directory named `<session-id>/` so primary transcripts, subagent logs, uploaded media, plans, and execution walkthroughs stay cleanly grouped and are deleted atomically when a session is removed.

### Session ID Prefixes

* Research sessions: `res_<ULID>` (e.g., `res_01J9X8K2M4N6P8Q0R2S4T6V8W0`)
* Work sessions (Desktop / VS Code / Chrome / Mobile / Cron): `wrk_<ULID>` (e.g., `wrk_01J9X9A1B2C3D4E5F6G7H8J9K0`)
* Inbound Connector sessions (allowlisted MCP events): `chn_<ULID>` (e.g., `chn_01J9X9D5E6F7G8H9J0K1L2M3N4`)
* Subagent logs: `sub_<ULID>` (e.g., `sub_01J9X9B9C8D7E6F5G4H3J2K1M0`)
* Media attachments: `med_<ULID>` (e.g., `med_01J9X9C1D2E3F4G5H6J7K8L9M0.media`)

### Research Session Bundle (`sessions/research/<research-session-id>/`)

Each Research session directory contains:

* `<research-session-id>.json` — Conversation messages, grounded `web_search` queries, fetched source previews, inline citation mappings, and model metadata.
* `<media-id>.media` — Binary media files uploaded by the user (paired with MIME type and original filename metadata inside `<research-session-id>.json`).

### Work & Connector Session Bundles (`sessions/work/<session-id>/` & `sessions/connectors/<connector-id>/<session-id>/`)

Each Work or Connector session directory contains:

* `<session-id>.json` — Primary conversation history, context snapshot metadata, tool call inputs/outputs, permission decisions, active `todos` list, `workspace_dir`, and `host` / `connector_id` origin. *(See `docs/SYSTEM-PROMPT-AND-SESSIONS.md` for the exact JSON field layout.)*
* `<subagent-session-id>.json` — Full isolated message and tool transcript for each child agent spawned via the `subagent` tool, linked via `subagent_session_id` on the parent's `tool_use` block in `<session-id>.json` and `parent_session_id` inside `<subagent-session-id>.json` (see `docs/SYSTEM-PROMPT-AND-SESSIONS.md`).
* `<media-id>.media` — Screenshots, pasted images, or attachments uploaded/received during the session.

> **Workspace-Local Plan & Summary Artifacts (`<workspace_dir>/.operon/`):** When the user triggers `/plan` (Plan mode), the `create_plan` session tool writes the structured Markdown plan (`PLAN.md` or `<title-slug>.md`) inside `<workspace_dir>/.operon/` (falling back to `~/.operon/workspace/.operon/` for non-project Work sessions). Because `.operon/` resides inside the active workspace, subsequent turns use standard `fs_tools` to update the plan and write `SUMMARY.md` inside `.operon/` without needing special session-directory exemptions; these workspace-local artifacts are not synced to Google Drive.

## **Local Concurrency, Atomic Writes & Watchers** 

Because **Operon Desktop**, **Operon for VS Code**, and **Operon for Chrome** run concurrently on the same machine and share `~/.operon/`, `operon-rs` enforces strict file-safety guarantees:

1. **Atomic Write-Temp-Rename:** Every JSON or Markdown mutation writes first to a temporary sibling file (`.tmp-<uuid>`) in the same directory, flushes (`sync_all()`), and atomically renames it over the target path (`std::fs::rename`). Readers never observe torn or half-written JSON files.
2. **Scoped Write Locks:** Within a single `operon` daemon process, mutations to `index.json` or a specific `<session-id>.json` acquire an async per-file `tokio::sync::Mutex` so concurrent subagents or background cron jobs never clobber updates.
3. **Filesystem Watchers (`notify`):** Each active daemon watches `~/.operon/index.json`, `~/.operon/config/`, `~/.operon/memory/`, and `~/.operon/sessions/` with a `150ms` debounce window, emitting JSON-RPC `storage.changed` notifications to connected UI surfaces so sidebars and open sessions refresh immediately across apps.

## **Cross-Device Google Drive (`appDataFolder`) Synchronization**

Operon synchronizes user state across Desktop, Mobile, VS Code, and Chrome using the user's hidden Google Drive `appDataFolder` (`https://www.googleapis.com/auth/drive.appdata`) with zero intermediate servers.

### Sync Scope Matrix

| Path in `~/.operon/` | Synced to Drive `appDataFolder`? | Notes |
| :--- | :--- | :--- |
| `index.json` | **Yes** | Primary manifest used to detect new/updated/deleted sessions |
| `config/profile.json` | **Yes** | Syncs Google profile metadata, plain-JSON BYOK keys & autofill |
| `config/config.json` | **Yes** | Syncs UI font preferences, default workspace path & sync flags |
| `config/permissions.json` | **Yes** | Syncs tool policies; non-existent OS paths in `allowed_directories` are skipped locally & preserved on write |
| `config/mcp.json` | **Yes** | Syncs unified MCP connector definitions & inbound `allowlist` across desktop/IDE surfaces |
| `config/cron.json` | **Yes** | Syncs scheduled job definitions and run timestamps |
| `memory/**` | **Yes** | Syncs `SOUL.md`, `MEMORY.md`, and `<topic>.md` files |
| `sessions/research/**` | **Yes** | Syncs `<research-session-id>.json` and `.media` files ($\le 10\text{ MB}$) |
| `sessions/work/**` | **Yes** | Syncs session JSON, subagent JSON, and `.media` files ($\le 10\text{ MB}$) |
| `sessions/connectors/**` | **Yes** | Syncs allowlisted connector session bundles (`<session-id>.json`, subagent JSON, `.media` $\le 10\text{ MB}$) |
| `workspace/**` | **No (Local Only)** | Local working files and repositories remain strictly on the host machine |

### Path Mapping & Conflict Resolution

* **Logical Path Keying:** Because Google Drive `appDataFolder` stores files by logical name/metadata, each synced file is tracked in Drive by its relative POSIX path from `~/.operon/` (e.g., `config/mcp.json`, `sessions/connectors/mcp_telegram/chn_01.../chn_01....json`) alongside its SHA-256 checksum.
* **Last-Write-Wins + Safe Conflict Backup:**
  1. On app boot, sign-in, and periodic background sync intervals (plus immediate push after session turns), `operon-rs` compares local file SHA-256 hashes and `updated_at` timestamps against Drive `appDataFolder` metadata.
  2. Newer remote files download atomically to disk; newer local files upload to Drive.
  3. If both local and remote versions of the same file were modified offline since the last synced hash, the newer timestamp wins as the canonical file, and the losing copy is preserved locally as `<filename>.conflict-<unix-ts>` so zero user data is ever lost.
