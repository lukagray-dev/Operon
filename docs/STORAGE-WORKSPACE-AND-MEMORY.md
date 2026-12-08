# Operon Storage, Workspace & Memory Specification

This document defines the canonical local filesystem layout, JSON/Markdown configuration schemas, workspace isolation rules, session storage structure, memory sandboxing, and cross-device synchronization architecture inside `~/.operon/`. It serves as the single source of truth for `crates/operon-rs`.

## **Canonical Directory Tree (`~/.operon/`)**

All Operon configuration, persistent memory, default workspace files, and session histories live under `~/.operon/` (resolved via `dirs::home_dir().join(".operon")` on Windows, macOS, and Linux, or the app-private data directory on Android/iOS).

```text
~/.operon/
├── index.json                                      # Lightweight global session manifest for fast sidebar rendering & sync diffing
├── config/
│   ├── profile.json                                # Google OAuth user metadata, plain-JSON BYOK API keys, model defaults & autofill data
│   ├── config.json                                 # App preferences (UI fonts, Owner & Guest default workspace paths, sync flags)
│   ├── permissions.json                            # Role-based (`owner` vs `guest`) tool permissions & directory allowlists (see PERMISSION-and-TOOLS.md)
│   ├── channels.json                               # WhatsApp/Telegram connection settings & Owner-equivalent sender ID allowlist
│   ├── mcp.json                                    # MCP server definitions (stdio command/args/env, HTTP endpoints, enabled flags)
│   └── cron.json                                   # Scheduled jobs, heartbeats, intervals, and execution state (`last_run_at`)
├── memory/
│   ├── owner/                                      # Isolated persistent memory store for Owner sessions (`memory_*` tools only)
│   │   ├── SOUL.md                                 # Owner-facing agent persona, tone, and behavioral rules
│   │   ├── MEMORY.md                               # Core cross-session persistent facts & preferences for Owner
│   │   └── <topic>.md                              # Arbitrary topic/daily Markdown notes created via `memory_write` / `memory_edit`
│   └── guest/                                      # Isolated persistent memory store for Guest sessions (`memory_*` tools only)
│       ├── SOUL.md                                 # Guest-facing agent persona, boundaries, and public assistant rules
│       ├── MEMORY.md                               # Cross-session persistent facts safe for external Guest interactions
│       └── <topic>.md                              # Arbitrary topic Markdown notes scoped strictly to Guest sessions
├── workspace/                                      # Default local working directory for non-project Owner Work sessions (local-only, never synced)
└── sessions/
    ├── research/                                   # AI Research sessions (Owner-only; synced across all surfaces)
    │   └── <research-session-id>/                  # Dedicated directory per research session
    │       ├── <research-session-id>.json          # Full research thread, inline citations, source previews & metadata
    │       └── <media-id>.media                    # User-uploaded images/attachments referenced by the research session
    ├── work/                                       # Operon Work autonomous agent sessions from local/remote UI surfaces
    │   ├── owner/
    │   │   └── <session-id>/                       # Dedicated directory per Owner work session
    │   │   │   ├── <session-id>.json               # Main session conversation history, tool logs, todos & metadata
    │   │   │       ├── <subagent-session-id>.json      # Isolated subagent execution logs spawned via `subagent` tool
    │   │   │       ├── <media-id>.media                # Uploaded screenshots, images, or binary attachments
    │   │   │       ├── PLAN.md                         # Structured execution plan maintained during complex multi-step tasks
    │   │   │       └── SUMMARY.md                      # Conclusion and walkthrough report generated after executing PLAN.md
    │   └── guest/
    │       └── <session-id>/                       # Dedicated directory per Guest work session
    │           ├── <session-id>.json               # Main guest conversation history, tool logs, todos & metadata
    │           ├── <subagent-session-id>.json      # Isolated subagent logs (inheriting Guest permission sandbox)
    │           ├── <media-id>.media                # Media sent/received during the guest session
    │           ├── PLAN.md                         # Guest task plan (if tools enabled)
    │           └── SUMMARY.md                      # Conclusion and walkthrough report generated after executing PLAN.md
    ├── whatsapp/                                   # WhatsApp messaging channel sessions & bridge auth state
    │   ├── .auth/                                  # Local-only WhatsApp multi-device auth/session state (never synced to Drive)
    │   ├── owner/
    │   │   └── <session-id>/                       # Dedicated session bundle (`<session-id>.json`, `<subagent>.json`, `.media`, `PLAN.md`, `SUMMARY.md`)
    │   └── guest/
    │       └── <session-id>/                       # Dedicated session bundle for external WhatsApp contacts
    ├── telegram/                                   # Telegram messaging channel sessions
    │   ├── owner/
    │   │   └── <session-id>/                       # Dedicated session bundle (`<session-id>.json`, `<subagent>.json`, `.media`, `PLAN.md`, `SUMMARY.md`)
    │   └── guest/
    │       └── <session-id>/                       # Dedicated session bundle for external Telegram contacts
    └── <other-messaging-channels>/                 # Future connectors (Discord, Slack, etc.) following identical `owner/` & `guest/` layout
        ├── owner/
        │   └── <session-id>/
        └── guest/
            └── <session-id>/
```

## **First-Boot Initialization & Bootstrap Rules**

When `operon-rs` initializes `~/.operon/` on first launch (or when any required directory/file is missing), it executes an idempotent bootstrap routine using atomic file writes:

1. **Directory Creation:** Creates `~/.operon/`, `config/`, `memory/owner/`, `memory/guest/`, `workspace/`, `sessions/research/`, `sessions/work/owner/`, `sessions/work/guest/`, and `{owner,guest}/` session directories for all configured channels (`whatsapp`, `telegram`, `discord`, `slack`, `feishu`).
2. **Default Config Files:** Writes default JSON structures for `index.json`, `config/profile.json`, `config/config.json`, `config/permissions.json`, `config/channels.json`, `config/mcp.json`, and `config/cron.json` if absent.
3. **Default Workspace Allowlists:**
   * Pre-populates `profiles.owner.allowed_directories` in `config/permissions.json` with the portable tilde path `"~/.operon/workspace"` (matching `workspace.owner_default_dir` in `config/config.json`; expanded and canonicalized at runtime for cross-OS sync safety) so non-project Owner Work sessions work out of the box without prompting.
   * Leaves `profiles.guest.allowed_directories` empty (`[]`), `workspace.guest_default_dir` as `null`, and `profiles.guest.tools_enabled: false` by default.
4. **Default Memory Templates:** Bootstraps starter `SOUL.md` and `MEMORY.md` files inside **both** `memory/owner/` and `memory/guest/` if missing:
   * `memory/owner/SOUL.md` — Defines the direct, capable personal assistant persona for the Owner.
   * `memory/guest/SOUL.md` — Defines a polite, boundary-respecting public/client-facing persona for external contacts.
   * `memory/owner/MEMORY.md` & `memory/guest/MEMORY.md` — Initialized with clean Markdown headers ready for `memory_write` and `memory_edit`.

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
      "channel": null,
      "role": "owner",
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
      "channel": null,
      "role": "owner",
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
      "channel": "whatsapp",
      "role": "guest",
      "title": "Client Inquiry (+9198...)",
      "host": null,
      "workspace_dir": "~/project/example",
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

* **`host` vs. `channel` & `mode` Invariant:** `host` strictly identifies the originating UI shell (`"mobile" | "desktop" | "vscode" | "chrome" | null`). Channel-originated sessions (`channel != null`, e.g., `"whatsapp"` or `"telegram"`) set `"host": null`, `"mode": "work"`, and use the `chn_<ULID>` ID prefix—preventing any overlap with UI hosts or `"mode": "research"` (`res_<ULID>`).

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

Stores user interface preferences (matching `docs/UI-PREFERANCES.md`), default non-project workspace paths for both **Owner** and **Guest** sessions, synchronization settings, and desktop/session behavior defaults.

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
    "owner_default_dir": "~/.operon/workspace",
    "guest_default_dir": null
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

### `config/channels.json` (Messaging Channels & Owner Allowlist)

Stores messaging connector configuration uniformly across all five supported platforms (`whatsapp`, `telegram`, `discord`, `slack`, `feishu`) and each platform's `owner_allowlist`—the list of phone numbers or platform user IDs whose incoming messages are elevated to `role: "owner"` instead of defaulting to `role: "guest"`. Channel session histories and WhatsApp auth state live inside `~/.operon/sessions/<channel>/` rather than `config/`.

```json
{
  "version": 1,
  "whatsapp": {
    "id": "whatsapp",
    "enabled": false,
    "owner_allowlist": ["+919876543210"],
    "workspace_dir": "",
    "session_data_dir": "~/.operon/sessions/whatsapp/.auth",
    "bot_token": "",
    "app_token": "",
    "app_id": "",
    "app_secret": "",
    "guild_id": "",
    "domain": "feishu"
  },
  "telegram": {
    "id": "telegram",
    "enabled": false,
    "owner_allowlist": ["123456789"],
    "workspace_dir": "",
    "session_data_dir": "",
    "bot_token": "",
    "app_token": "",
    "app_id": "",
    "app_secret": "",
    "guild_id": "",
    "domain": "feishu"
  },
  "discord": {
    "id": "discord",
    "enabled": false,
    "owner_allowlist": [],
    "workspace_dir": "",
    "session_data_dir": "",
    "bot_token": "",
    "app_token": "",
    "app_id": "",
    "app_secret": "",
    "guild_id": "",
    "domain": "feishu"
  },
  "slack": {
    "id": "slack",
    "enabled": false,
    "owner_allowlist": [],
    "workspace_dir": "",
    "session_data_dir": "",
    "bot_token": "",
    "app_token": "",
    "app_id": "",
    "app_secret": "",
    "guild_id": "",
    "domain": "feishu"
  },
  "feishu": {
    "id": "feishu",
    "enabled": false,
    "owner_allowlist": [],
    "workspace_dir": "",
    "session_data_dir": "",
    "bot_token": "",
    "app_token": "",
    "app_id": "",
    "app_secret": "",
    "guild_id": "",
    "domain": "feishu"
  }
}
```

* **Role & Storage Resolution Rule:** When a message arrives from a messaging channel (`whatsapp`, `telegram`, `discord`, `slack`, or `feishu`), `operon-rs` normalizes the sender identifier (E.164 phone number for WhatsApp; platform user ID for Telegram/Discord/Slack/Feishu) and checks `channels[platform].owner_allowlist`:
  * Match found $\rightarrow$ `role = "owner"` (routes memory to `memory/owner/` and session files to `sessions/<channel>/owner/<session-id>/`).
  * No match $\rightarrow$ `role = "guest"` (routes memory to `memory/guest/` and session files to `sessions/<channel>/guest/<session-id>/`).

### `config/mcp.json` (MCP Server Definitions)

Stores Model Context Protocol server connection definitions separately from per-tool permissions (`config/permissions.json`).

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
    }
  }
}
```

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
      "role": "owner",
      "prompt": "Check my calendar and summarize top AI engineering news.",
      "delivery": {
        "channel": "telegram",
        "target_id": "123456789"
      },
      "last_run_at": "2026-12-01T08:00:02Z",
      "last_status": "ok"
    }
  ]
}
```

* **Cron Session Storage & Delivery:** Each scheduled execution runs as an isolated Work session bundle under `~/.operon/sessions/work/{owner|guest}/wrk_<ULID>/` (`"mode": "work"`, `"host": null`, `"channel": null`), and dispatches its final output to `delivery.channel` / `delivery.target_id` if configured.

## **Workspace Management & Dynamic Directory Escalation**

### Owner Work Sessions vs. Guest Work Sessions

1. **Owner Non-Project Work Session:**
   * Triggered when the Owner starts a general Work session without opening a specific repository or folder (e.g., from Desktop home, Mobile Remote Cockpit, Chrome, or an Owner-allowlisted WhatsApp/Telegram chat).
   * Defaults to `workspace.owner_default_dir` in `config/config.json` (`~/.operon/workspace/` by default).
   * Because `~/.operon/workspace/` is pre-registered in `profiles.owner.allowed_directories`, the agent can operate inside it immediately according to `fs_tools` rules.
2. **Owner Project Work Session:**
   * Triggered when the Owner opens a specific project folder in **Operon Desktop** or opens a workspace folder in **Operon for VS Code**.
   * The active `workspace_dir` is injected into the session's system prompt initial snapshot *(see `docs/SYSTEM-PROMPT-AND-SESSIONS.md`)* and persisted in `<session-id>.json`. 
3. **Guest Work Sessions (Messaging Channels):**
   * Because external guests interact through messaging channels (WhatsApp, Telegram, etc.) and cannot open a local project folder directly, their default working directory is governed by `workspace.guest_default_dir` in `config/config.json` (configurable by the Owner in Settings, alongside `profiles.guest.allowed_directories`):
     * **When `workspace.guest_default_dir` is set** (and exists inside `profiles.guest.allowed_directories`): That directory is injected as `workspace_dir` in the Guest's system prompt snapshot, while any additional folders in `profiles.guest.allowed_directories` remain accessible if explicitly referenced in the messages.
     * **When `workspace.guest_default_dir` is `null` or unset:**
       * If `profiles.guest.allowed_directories` contains one or more valid local directories, `operon-rs` falls back to the **first valid entry** in `profiles.guest.allowed_directories` as `workspace_dir`.
       * If `profiles.guest.allowed_directories` is **empty (`[]`)** (even if the Owner toggled `profiles.guest.tools_enabled: true`), `workspace_dir` resolves to `null` ("No workspace directory configured"). Non-filesystem global tools (`web_search`, `web_fetch`, etc.) still operate according to `profiles.guest.global_tools`, while any `fs_tools` call is deterministically blocked at Step 2 (`DENY`) with a clear message instructing the model that no guest directory has been permitted by the Owner.

### Out-of-Bounds Directory Approval (`config/permissions.json` Step 2)

As specified in **Step 2 (`Directory Boundary Check`)** of `docs/PERMISSION-and-TOOLS.md`, `PermissionEvaluator` in `crates/operon-rs` enforces role-aware out-of-bounds directory handling whenever an `fs_tool` targets a path outside `profiles[role].allowed_directories`:

* **Guest Sessions (`role == "guest"`):** If `profiles.guest.allowed_directories` is empty or the canonical target path falls outside `profiles.guest.allowed_directories`, `PermissionEvaluator` **immediately fails closed (`DENY`)** without prompting.
* **Owner Sessions (`role == "owner"`):** Whenever the agent invokes an `fs_tool` targeting a directory outside `profiles.owner.allowed_directories` (whether upon opening a new project directory or touching an external path mid-session), `operon-rs` suspends the tool call and dispatches a three-option out-of-bounds directory access prompt to the Owner:
  1. **Allow & Add to Allowlist:** Canonicalizes the project/directory root, appends it to `profiles.owner.allowed_directories` in `config/permissions.json`, and executes the tool (subject to Step 3 per-tool rules).
  2. **Allow Once:** Approves **strictly this single tool invocation** in memory without persisting to `config/permissions.json` and without caching for the session. If the model attempts to access the same out-of-bounds directory on a subsequent tool call, the Owner is prompted again.
  3. **Deny:** Blocks the tool call and returns a structured `PermissionDenied` message to the LLM.

## **Persistent Memory Architecture (`~/.operon/memory/`)**

Memory is strictly partitioned into `memory/owner/` and `memory/guest/` and accessed exclusively through dedicated `memory_*` tools (`memory_search`, `memory_read`, `memory_write`, `memory_edit`, `memory_list`, `memory_delete`).

### Isolation & Tool Enforcement

* **Role-Bound Root Resolution:**
  * When `session.role == "owner"`, all `memory_*` tools resolve relative paths strictly against `~/.operon/memory/owner/`.
  * When `session.role == "guest"`, all `memory_*` tools resolve relative paths strictly against `~/.operon/memory/guest/`.
* **Path Traversal Prevention:** `operon-rs` canonicalizes every `memory_*` target path and verifies `canonical_target.starts_with(role_memory_root)`. Any `..` escape attempt is rejected immediately.
* **Filesystem Tool Isolation:** Standard `fs_tools` (`read_files`, `write_file`, `edit_file`, `grep_search`, `view_media`, etc.) are **blocked from accessing `~/.operon/memory/`** unless the Owner explicitly adds `~/.operon/memory` to `allowed_directories`. This prevents prompt-injected workspace files or guest sessions from reading or tampering with `SOUL.md` or `MEMORY.md` via filesystem tools.

### Shared Grep Engine for `memory_search`

Rather than maintaining a separate indexing or SQLite engine, `memory_search` reuses Operon's internal pure-Rust **`grep_search` engine** directly, scoped strictly to `role_memory_root` (`~/.operon/memory/owner/` or `~/.operon/memory/guest/`):

1. Accepts the same text or regex query pattern and case-sensitivity options as `grep_search`.
2. Scans all `*.md` files inside the active role's memory directory and returns matching file paths (relative to the role memory root), line numbers, and surrounding context lines so the agent can follow up with `memory_read`, `memory_write`, or `memory_edit`.

## **Session Bundles (`~/.operon/sessions/`)**

Every session—across **Research**, **Work**, and **Messaging Channels** (`whatsapp/`, `telegram/`, etc.)—is stored in its own dedicated directory named `<session-id>/` so primary transcripts, subagent logs, uploaded media, plans, and execution walkthroughs stay cleanly grouped and are deleted atomically when a session is removed.

### Session ID Prefixes

* Research sessions: `res_<ULID>` (e.g., `res_01J9X8K2M4N6P8Q0R2S4T6V8W0`)
* Work sessions (Desktop / VS Code / Chrome / Mobile): `wrk_<ULID>` (e.g., `wrk_01J9X9A1B2C3D4E5F6G7H8J9K0`)
* Channel sessions (WhatsApp / Telegram / etc.): `chn_<ULID>` (e.g., `chn_01J9X9D5E6F7G8H9J0K1L2M3N4`)
* Subagent logs: `sub_<ULID>` (e.g., `sub_01J9X9B9C8D7E6F5G4H3J2K1M0`)
* Media attachments: `med_<ULID>` (e.g., `med_01J9X9C1D2E3F4G5H6J7K8L9M0.media`)

### Research Session Bundle (`sessions/research/<research-session-id>/`)

All Research sessions belong to the Owner and do not separate `owner/` and `guest/`. Each session directory contains:

* `<research-session-id>.json` — Conversation messages, grounded `web_search` queries, fetched source previews, inline citation mappings, and model metadata.
* `<media-id>.media` — Binary media files uploaded by the user (paired with MIME type and original filename metadata inside `<research-session-id>.json`).

### Work & Channel Session Bundles (`sessions/{work|whatsapp|telegram|...}/{owner|guest}/<session-id>/`)

Work sessions and messaging channel sessions are partitioned by role (`owner/` vs `guest/`). Each session directory contains:

* `<session-id>.json` — Primary conversation history, context snapshot metadata, tool call inputs/outputs, permission decisions, active `todos` list, `workspace_dir`, and `host` / `channel` origin. *(See `docs/SYSTEM-PROMPT-AND-SESSIONS.md` for the exact JSON field layout.)*
* `<subagent-session-id>.json` — Full isolated message and tool transcript for each child agent spawned via the `subagent` tool, linked via `subagent_session_id` on the parent's `tool_use` block in `<session-id>.json` and `parent_session_id` inside `<subagent-session-id>.json` (see `docs/SYSTEM-PROMPT-AND-SESSIONS.md`).
* `<media-id>.media` — Screenshots, pasted images, or channel attachments uploaded/received during the session.
* `PLAN.md` — Optional structured Markdown plan written and updated by the agent before/during complex multi-step tasks.
* `SUMMARY.md` — Optional Markdown conclusion and walkthrough of `PLAN.md` written after executing the plan, detailing changes made, verification steps, and outcomes.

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
| `config/config.json` | **Yes** | Syncs UI font preferences, default workspace paths & sync flags |
| `config/permissions.json` | **Yes** | Syncs tool policies; non-existent OS paths in `allowed_directories` are skipped locally & preserved on write |
| `config/channels.json` | **Yes** | Syncs channel settings & `owner_allowlist` |
| `config/mcp.json` | **Yes** | Syncs MCP server definitions across desktop/IDE surfaces |
| `config/cron.json` | **Yes** | Syncs scheduled job definitions and run timestamps |
| `memory/owner/**` & `memory/guest/**` | **Yes** | Syncs `SOUL.md`, `MEMORY.md`, and `<topic>.md` files |
| `sessions/research/**` | **Yes** | Syncs `<research-session-id>.json` and `.media` files ($\le 10\text{ MB}$) |
| `sessions/work/{owner\|guest}/**` | **Yes** | Syncs session JSON, subagent JSON, `PLAN.md`, `SUMMARY.md`, and `.media` files ($\le 10\text{ MB}$) |
| `sessions/{whatsapp\|telegram\|...}/{owner\|guest}/**` | **Yes** | Syncs channel session bundles (`<session-id>.json`, subagent JSON, `PLAN.md`, `SUMMARY.md`, `.media` $\le 10\text{ MB}$) |
| `workspace/**` | **No (Local Only)** | Local working files and repositories remain strictly on the host machine |
| `sessions/whatsapp/.auth/**` | **No (Local Only)** | Device-bound multi-device WhatsApp auth keys stay local to the host running the bridge |

### Path Mapping & Conflict Resolution

* **Logical Path Keying:** Because Google Drive `appDataFolder` stores files by logical name/metadata, each synced file is tracked in Drive by its relative POSIX path from `~/.operon/` (e.g., `config/mcp.json`, `sessions/whatsapp/guest/chn_01.../chn_01....json`) alongside its SHA-256 checksum.
* **Last-Write-Wins + Safe Conflict Backup:**
  1. On app boot, sign-in, and periodic background sync intervals (plus immediate push after session turns), `operon-rs` compares local file SHA-256 hashes and `updated_at` timestamps against Drive `appDataFolder` metadata.
  2. Newer remote files download atomically to disk; newer local files upload to Drive.
  3. If both local and remote versions of the same file were modified offline since the last synced hash, the newer timestamp wins as the canonical file, and the losing copy is preserved locally as `<filename>.conflict-<unix-ts>` so zero user data is ever lost.
