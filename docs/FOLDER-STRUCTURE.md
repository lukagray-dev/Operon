# Operon Root Folder Structure

This document defines the canonical monorepo layout for **Operon**, aligning the shared Rust backend, shared static frontend, and four host shells (`Mobile`, `Desktop`, `VS Code`, `Chrome`) described in `docs/IDEA.md` and `docs/UI-PREFERANCES.md`.

## Directory Tree

```text
Operon/
├── Cargo.toml                      # Root Cargo workspace, [workspace.dependencies], and size-optimized [profile.release]
├── Cargo.lock                      # Shared lockfile across all crates and Tauri
├── AGENTS.md                       # Engineering & agent operating standards
├── README.md                       # Repository overview
├── LICENSE
├── NOTICE
├── .gitignore
├── .vscode/                        # VS Code Run & Debug (`F5` extension host) and build tasks
│   ├── launch.json
│   ├── tasks.json
│   ├── settings.json
│   └── extensions.json
│
├── crates/                         # Shared Rust engine & bridge (no UI or host-shell code)
│   ├── operon-rs/                  # Self-contained core engine (store, sync, LLM clients, Work/Research/Browser, permissions, MCP, cron)
│   ├── operon-bridge/              # Unified JSON-RPC 2.0 router lib (`src/lib.rs`) + `operon` daemon (`src/bin/operon.rs`)
│   │
├── apps/                           # Shared UI + thin host shells (zero duplicated core logic or UI)
│   ├── ui/                         # Single shared static frontend (pure TypeScript + HTML + CSS)
│   │   ├── package.json            # Minimal build/test scripts & TypeScript devDependencies (no Vite/frameworks)
│   │   ├── tsconfig.json           # Compiles src/ts/ -> dist/js/
│   │   ├── tsconfig.test.json      # Compiles unit tests -> .test-dist/ (gitignored)
│   │   ├── scripts/
│   │   │   └── build-assets.mjs    # Copies src/index.html, src/css/, and src/assets/ -> dist/
│   │   ├── tests/                  # Unit tests for host detection, RpcClient, titlebar & left sidebar
│   │   ├── src/                    # Authored UI source (checked into git)
│   │   │   ├── index.html          # Single HTML entry point for all 4 surfaces
│   │   │   ├── assets/             # UI runtime SVGs, icons, KaTeX, xterm, and bundled fonts
│   │   │   ├── css/                # app.css ([data-host] base rules), shared/tokens.css, titlebar/, left-sidebar/
│   │   │   └── ts/
│   │   │       ├── app.ts          # Boot coordinator: detectHost -> initRpc -> mount feature modules
│   │   │       └── shared/         # Core UI infrastructure only (host.ts, rpc.ts, types.ts, state.ts, mockTransport.ts, dialog.ts)
│   │   └── dist/                   # Compiled & assembled static bundle (gitignored, consumed by all apps)
│   │       ├── index.html
│   │       ├── js/                 # Compiled output from src/ts/
│   │       ├── css/                # Copied styles from src/css/
│   │       └── assets/             # Copied UI assets from src/assets/
│   │
│   ├── tauri/                      # Desktop (Windows/macOS/Linux) + Mobile (Android/iOS) via Tauri v2
│   │   └── src-tauri/              # Tauri crate, tauri.conf.json (frontendDist -> ../../ui/dist), icons & gen/android
│   │       ├── Cargo.toml
│   │       ├── tauri.conf.json
│   │       ├── build.rs
│   │       ├── capabilities/
│   │       ├── icons/
│   │       ├── gen/android/        # Generated Tauri Android Gradle project
│   │       └── src/                # lib.rs (Mobile IPC / Desktop daemon bridge), daemon.rs, main.rs
│   ├── vscode/                     # VS Code Extension
│   │   ├── package.json            # Extension manifest & Node extension-host scripts
│   │   ├── tsconfig.json           # Compiles src/ -> out/ (gitignored)
│   │   ├── tsconfig.test.json
│   │   ├── media/                  # Activity Bar icon
│   │   ├── src/                    # extension.ts, daemonClient.ts, webviewHtml.ts
│   │   ├── tests/                  # Bridge & HTML-rewriting tests
│   │   ├── ui/                     # Staged copy of apps/ui/dist/ for .vsix packaging (gitignored)
│   │   └── bin/                    # Staged `operon` binary for .vsix packaging (gitignored)
│   └── chrome/                     # Chrome / Edge MV3 Side Panel Extension
│       ├── manifest.json           # MV3 permissions (sidePanel, nativeMessaging, activeTab)
│       ├── icons/                  # Extension PNG icons (16, 32, 48, 128)
│       ├── native-host/            # Chrome Native Messaging manifest template (dev.operon.host)
│       ├── src/                    # background.js (Side Panel + Native Messaging forwarder)
│       ├── ui/                     # Staged copy of apps/ui/dist/ (gitignored)
│       └── bin/                    # Staged `operon` binary + dev.operon.host.json (gitignored)
│
├── assets/                         # Repo-level brand & project assets (logo.svg, logo_background.svg, logo.png)
├── docs/                           # Architecture, vision, and design specifications
│   ├── IDEA.md
│   ├── FOLDER-STRUCTURE.md
│   ├── UI-PREFERANCES.md
│   ├── PERMISSION-and-TOOLS.md
│   ├── STORAGE-WORKSPACE-AND-MEMORY.md
│   ├── SYSTEM-PROMPT-AND-SESSIONS.md
│   ├── TOOLS-AND-RESEARCH.md
│   ├── RPC-AND-TRANSPORTS.md
│   └── UI-ARCHITECTURE-AND-MOCKING.md
├── scripts/                        # Cross-surface build, Desktop/Mobile/Chrome runners, catalog sync & Native Messaging setup
│   ├── build-all.mjs
│   ├── tauri-prepare.mjs
│   ├── update-model-catalog.mjs / .bat
│   ├── run-desktop.mjs / .bat
│   ├── run-mobile.mjs / .bat
│   ├── run-chrome.mjs / .cmd
│   ├── register-chrome-host.mjs
│   └── lib/                        # android-adb.mjs, chrome-id.mjs
└── tests/                          # Workspace-level E2E daemon & script tests (e2e-rpc.mjs, scripts.test.mjs)
```

## Layer Responsibilities & Boundaries

### 1. Rust Workspace (`Cargo.toml` + `crates/`)

* **Centralized Dependencies & Release Profile:** Root `Cargo.toml` defines `[workspace]` (`members = ["crates/*", "apps/tauri/src-tauri"]`), `[workspace.dependencies]`, and a size-optimized `[profile.release]` (`opt-level = "z"`, `lto = true`, `codegen-units = 1`, `panic = "abort"`, `strip = true`).
* **Linear Crate & Host Dependency Graph:**

```text
┌──────────────┬───────────────┬──────────────┐
│ apps/tauri   │  apps/vscode  │ apps/chrome  │  (All 4 frontends / host shells)
└──────┬───────┴───────┬───────┴──────┬───────┘
       │               │              │
       └───────────────┼──────────────┘
                       ▼
                operon-bridge    (JSON-RPC 2.0 router lib + `operon` daemon binary)
                       │
                       ▼
                   operon-rs     (Self-contained core engine: store, sync, LLM clients,
                                  Work/Research/Browser runtimes, permissions, MCP, cron, channels)
```

* **`operon-rs`:** Self-contained core engine holding shared domain types, error types, atomic JSON/Markdown persistence (`~/.operon/index.json`, `config/*.json`, `memory/`, `sessions/`), `notify` file-watcher helpers, Google OAuth 2.0 PKCE + Drive `appDataFolder` sync, BYOK LLM provider clients, `PermissionEvaluator`, the `Operon Work` runtime (autonomous filesystem/shell tools, `SOUL.md` / `MEMORY.md` memory, unified MCP connectors client, scheduled heartbeats/cron), the grounded `AI Research` (`web_search` + `web_fetch`) synthesis pipeline, and browser automation tools.
* **`operon-bridge`:** Exposes the unified JSON-RPC 2.0 router as a library (`src/lib.rs`, compiled directly into `apps/tauri/src-tauri` for Mobile IPC) and provides the lightweight `operon` daemon binary (`src/bin/operon.rs` for `--stdio` and Chrome `--native-messaging`).

#### Internal Structure of `crates/operon-rs/`

`crates/operon-rs/src/` organizes subsystems as internal Rust modules (avoiding nested sub-crate boilerplate while keeping clean module boundaries, `#[cfg]` mobile gating, and `< 1,000` LOC per file):

```text
crates/operon-rs/
├── Cargo.toml
└── src/
    ├── lib.rs                              # Public engine facade + `prelude` re-exported to `operon-bridge`
    ├── error.rs                            # Unified `OperonError` & `Result<T>`
    │
    ├── events/                             # Zero-I/O bidirectional types (`SessionEvent`, `SessionCommand`, `WorkSpan` ticks)
    │   ├── mod.rs
    │   └── session.rs
    │
    ├── providers/                          # LLM provider identity, catalog, discovery & redacted credentials
    │   ├── mod.rs
    │   ├── provider.rs                     # `Provider` enum & wire family mapping
    │   ├── model.rs                        # `ModelConfig` & `ModelSpec`
    │   ├── catalog.rs                      # Built-in model context limits & capability metadata
    │   ├── discovery.rs                    # Live provider `/models` discovery
    │   ├── credentials.rs                  # `SecretString` (log-redacted) & `ApiCredentials`
    │   ├── capabilities.rs                 # Vision/video, streaming & auth header capabilities
    │   └── data/
    │       └── models.json
    │
    ├── config/                             # `~/.operon/` paths, atomic I/O, `notify` watcher, JSON schemas & bootstrap
    │   ├── mod.rs
    │   ├── paths.rs                        # `OperonPaths` (`~/.operon/`, tilde expansion, mobile private storage)
    │   ├── atomic.rs                       # `.tmp-<uuid>` -> `sync_all()` -> `rename` + per-file `tokio::sync::Mutex`
    │   ├── watcher.rs                      # 150ms debounced `notify` watcher -> `storage.changed`
    │   ├── schema/                         # Comment-free `serde_json` config schemas (`version: 1`)
    │   │   ├── mod.rs
    │   │   ├── index.rs                    # `index.json` session manifest & `content_hash`
    │   │   ├── profile.rs                  # `config/profile.json` (Google metadata, BYOK keys, defaults, autofill)
    │   │   ├── app.rs                      # `config/config.json` (UI fonts, default workspace, sync flags)
    │   │   ├── permissions.rs              # `config/permissions.json` (allowlists & tool policies)
    │   │   ├── mcp.rs                      # `config/mcp.json` (unified stdio/HTTP MCP connectors & optional inbound allowlists)
    │   │   └── cron.rs                     # `config/cron.json` (scheduled jobs, heartbeats & `last_run_at`)
    │   └── loader/
    │       ├── mod.rs
    │       ├── bootstrap.rs                # First-boot `~/.operon/` directory, JSON & `SOUL.md`/`MEMORY.md` creation
    │       └── persistence.rs              # Atomic load/save + cross-OS `allowed_directories` preservation
    │
    ├── sync/                               # Google OAuth 2.0 PKCE + Firebase IdP exchange & Drive `appDataFolder` sync
    │   ├── mod.rs
    │   ├── device.rs                       # Persistent `dev_<ULID>` + OS hostname in `device.local.json`
    │   ├── oauth.rs                        # Google OAuth 2.0 PKCE + OS Keychain / Android Keystore + Firebase `signInWithIdp`
    │   └── drive.rs                        # `appDataFolder` SHA-256/timestamp diffing & `.conflict-<ts>` backups
    │
    ├── policy/                             # `PermissionEvaluator` 5-step gate & approval routing
    │   ├── mod.rs
    │   ├── evaluator.rs                    # Exemptions -> `tools_enabled` -> dir sandbox -> rule -> dispatch
    │   ├── path_guard.rs                   # Canonical path containment, cross-OS skip & `memory/` protection
    │   └── approval.rs                     # 3-choice OOB prompt & per-tool `ask` suspension
    │
    ├── context/                            # Canonical message model + pre-turn context pipeline
    │   ├── mod.rs
    │   ├── types.rs                        # `ContentBlock`, `Message`, `InitialSnapshot`, `WorkSpan`, `SourceEntry`, `TodoItem`
    │   ├── normalize/                      # Provider wire adapters & streaming assembly
    │   │   ├── mod.rs
    │   │   ├── assembler.rs                # `StreamAssembler` (tool arg buffers & `reasoning_signature` flushing)
    │   │   ├── openai/                     # OpenAI Chat Completions & OpenRouter compatible adapter
    │   │   │   ├── mod.rs
    │   │   │   ├── messages.rs
    │   │   │   ├── tools.rs
    │   │   │   └── stream.rs
    │   │   ├── anthropic/                  # Anthropic Messages API & thinking-block signature continuity
    │   │   │   ├── mod.rs
    │   │   │   ├── messages.rs
    │   │   │   ├── tools.rs
    │   │   │   ├── reasoning.rs
    │   │   │   └── stream.rs
    │   │   └── google/                     # Google Gemini `GenerateContent` adapter & `turn_timestamp` folding
    │   │       ├── mod.rs
    │   │       ├── messages.rs
    │   │       ├── tools.rs
    │   │       └── stream.rs
    │   ├── sanitizer/                      # Pure pre-flight cleanup (zero I/O)
    │   │   ├── mod.rs
    │   │   ├── orphans.rs                  # Drop unmatched `tool_use` / `tool_result` blocks
    │   │   ├── timestamp.rs                # Per-turn `turn_timestamp` injection & provider wire translation
    │   │   └── integrity.rs                # Role alternation, call-ID dedup & UI-metadata stripping
    │   ├── token_tracker/                  # Prompt token estimation & `95%` compaction trigger
    │   │   ├── mod.rs
    │   │   ├── budget.rs
    │   │   └── estimator.rs
    │   └── compaction/                     # Pure non-destructive sliding-bookmark compaction algorithm (no runner/store side effects)
    │       ├── mod.rs
    │       ├── prompt.rs                   # Fixed `=== COMPACTION INSTRUCTIONS ===` prompt
    │       └── engine.rs                   # Summarizes `active_from_message_index..` into a `kind: "compaction"` checkpoint
    │
    ├── tools/                              # Dispatcher + built-in tool groups (3-part raw-text error contract)
    │   ├── mod.rs
    │   ├── dispatcher/
    │   │   ├── mod.rs
    │   │   ├── dispatch.rs                 # Pre-execution JSON arg validation, execution & raw-text error formatting
    │   │   ├── register.rs                 # Tool schema registry & `initial_snapshot.loaded_tools` filtering
    │   │   └── ledger.rs                   # `ReadLedger` (read-before-write/edit tracking; cleared on compaction)
    │   ├── fs/                             # Path-dependent `fs_tools` (7 tools)
    │   │   ├── mod.rs
    │   │   ├── read_files/                 # Targeted `#start-end` / `#start-EOF`, binary guard, 1,000-line cap
    │   │   │   ├── mod.rs
    │   │   │   ├── args.rs
    │   │   │   ├── executor.rs
    │   │   │   ├── output.rs
    │   │   │   ├── error.rs
    │   │   │   └── tests.rs
    │   │   ├── list_dir/                   # `[DIR]`/`[FILE]` listing with sizes & depth 1..=10
    │   │   │   ├── mod.rs
    │   │   │   ├── args.rs
    │   │   │   ├── executor.rs
    │   │   │   ├── output.rs
    │   │   │   ├── error.rs
    │   │   │   └── tests.rs
    │   │   ├── glob_search/                # `.gitignore`-aware glob matching via `globset` + `ignore`
    │   │   │   ├── mod.rs
    │   │   │   ├── args.rs
    │   │   │   ├── executor.rs
    │   │   │   ├── output.rs
    │   │   │   ├── error.rs
    │   │   │   └── tests.rs
    │   │   ├── grep_search/                # Shared regex search engine (also reused by `memory_search`)
    │   │   │   ├── mod.rs
    │   │   │   ├── args.rs
    │   │   │   ├── executor.rs
    │   │   │   ├── output.rs
    │   │   │   ├── error.rs
    │   │   │   └── tests.rs
    │   │   ├── write_file/                 # Atomic batch `create` / `overwrite` / `append`
    │   │   │   ├── mod.rs
    │   │   │   ├── args.rs
    │   │   │   ├── executor.rs
    │   │   │   ├── output.rs
    │   │   │   ├── error.rs
    │   │   │   └── tests.rs
    │   │   ├── edit_file/                  # Multi-hunk exact + 6-pass fuzzy search-and-replace
    │   │   │   ├── mod.rs
    │   │   │   ├── args.rs
    │   │   │   ├── executor.rs
    │   │   │   ├── output.rs
    │   │   │   ├── error.rs
    │   │   │   └── tests.rs
    │   │   └── view_media/                 # Image/video multimodal loader (MIME, 20 MB cap, capability check)
    │   │       ├── mod.rs
    │   │       ├── args.rs
    │   │       ├── executor.rs
    │   │       ├── output.rs
    │   │       ├── error.rs
    │   │       └── tests.rs
    │   ├── memory/                         # `~/.operon/memory/` tools (6 tools)
    │   │   ├── mod.rs
    │   │   ├── guard.rs                    # Memory root resolution, `..` traversal guard & `SOUL.md`/`MEMORY.md` lock
    │   │   ├── memory_list/
    │   │   │   ├── mod.rs
    │   │   │   ├── args.rs
    │   │   │   ├── executor.rs
    │   │   │   ├── output.rs
    │   │   │   ├── error.rs
    │   │   │   └── tests.rs
    │   │   ├── memory_read/
    │   │   │   ├── mod.rs
    │   │   │   ├── args.rs
    │   │   │   ├── executor.rs
    │   │   │   ├── output.rs
    │   │   │   ├── error.rs
    │   │   │   └── tests.rs
    │   │   ├── memory_search/              # Reuses `fs::grep_search` scoped to `~/.operon/memory/`
    │   │   │   ├── mod.rs
    │   │   │   ├── args.rs
    │   │   │   ├── executor.rs
    │   │   │   ├── output.rs
    │   │   │   ├── error.rs
    │   │   │   └── tests.rs
    │   │   ├── memory_write/
    │   │   │   ├── mod.rs
    │   │   │   ├── args.rs
    │   │   │   ├── executor.rs
    │   │   │   ├── output.rs
    │   │   │   ├── error.rs
    │   │   │   └── tests.rs
    │   │   ├── memory_edit/
    │   │   │   ├── mod.rs
    │   │   │   ├── args.rs
    │   │   │   ├── executor.rs
    │   │   │   ├── output.rs
    │   │   │   ├── error.rs
    │   │   │   └── tests.rs
    │   │   └── memory_delete/
    │   │       ├── mod.rs
    │   │       ├── args.rs
    │   │       ├── executor.rs
    │   │       ├── output.rs
    │   │       ├── error.rs
    │   │       └── tests.rs
    │   ├── web/                            # Grounded internet tools (shared by Work & AI Research)
    │   │   ├── mod.rs
    │   │   ├── web_search/                 # DuckDuckGo search
    │   │   │   ├── mod.rs
    │   │   │   ├── args.rs
    │   │   │   ├── executor.rs
    │   │   │   ├── output.rs
    │   │   │   ├── error.rs
    │   │   │   └── tests.rs
    │   │   └── web_fetch/                  # SSRF guard + HTML-to-Markdown extraction
    │   │       ├── mod.rs
    │   │       ├── args.rs
    │   │       ├── executor.rs
    │   │       ├── output.rs
    │   │       ├── error.rs
    │   │       └── tests.rs
    │   ├── shell/                          # Non-mobile `#[cfg]` shell execution & background task registry
    │   │   ├── mod.rs
    │   │   ├── tasks.rs                    # Per-session `TaskRegistry` (live head/tail buffers, reaper, kill_all)
    │   │   ├── run_command/                # Subprocess runner (`CI=true`, `wait_ms`, `is_daemon`, 10k-char cap)
    │   │   │   ├── mod.rs
    │   │   │   ├── args.rs
    │   │   │   ├── executor.rs
    │   │   │   ├── output.rs
    │   │   │   ├── error.rs
    │   │   │   └── tests.rs
    │   │   └── manage_task/                # Manage backgrounded tasks (`list`, `status`, `send_input`, `kill`)
    │   │       ├── mod.rs
    │   │       ├── args.rs
    │   │       ├── executor.rs
    │   │       ├── output.rs
    │   │       ├── error.rs
    │   │       └── tests.rs
    │   ├── session_tools/                  # Built-in conversational, task-tracking & MCP discovery tools
    │   │   ├── mod.rs
    │   │   ├── mcp/                        # On-demand MCP catalog and tool loading (MCP-capable runners)
    │   │   │   ├── mod.rs
    │   │   │   ├── list_mcp/                # List available servers and short descriptions
    │   │   │   └── load_mcp_tools/          # Load one server's eligible tool schemas into the active turn
    │   │   ├── todo/
    │   │   │   ├── mod.rs
    │   │   │   ├── store.rs                # Session-scoped `todos` state backing `todo_*`
    │   │   │   ├── todo_create/
    │   │   │   │   ├── mod.rs
    │   │   │   │   ├── args.rs
    │   │   │   │   ├── executor.rs
    │   │   │   │   ├── output.rs
    │   │   │   │   ├── error.rs
    │   │   │   │   └── tests.rs
    │   │   │   ├── todo_update/
    │   │   │   │   ├── mod.rs
    │   │   │   │   ├── args.rs
    │   │   │   │   ├── executor.rs
    │   │   │   │   ├── output.rs
    │   │   │   │   ├── error.rs
    │   │   │   │   └── tests.rs
    │   │   │   └── todo_list/
    │   │   │       ├── mod.rs
    │   │   │       ├── args.rs
    │   │   │       ├── executor.rs
    │   │   │       ├── output.rs
    │   │   │       ├── error.rs
    │   │   │       └── tests.rs
    │   │   ├── ask_question/               # Always-allowed interactive clarification prompt
    │   │   ├── create_plan/                # Turn-scoped `/plan` tool writing `<workspace_dir>/.operon/<plan>.md`
    │   │   │   ├── mod.rs
    │   │   │   ├── args.rs
    │   │   │   ├── executor.rs
    │   │   │   ├── output.rs
    │   │   │   ├── error.rs
    │   │   │   └── tests.rs
    │   │   └── subagent/                   # `subagent` schema/args/output (child loop executed by `session::runner::subagent`)
    │   │       ├── mod.rs
    │   │       ├── args.rs
    │   │       ├── executor.rs
    │   │       ├── output.rs
    │   │       ├── error.rs
    │   │       └── tests.rs
    │   └── browser/                        # Browser automation tools (Chrome Native Messaging / Desktop CDP; non-mobile `#[cfg]`)
    │       ├── mod.rs                      # `BrowserHost` async trait implemented/bridged by `operon-bridge`
    │       ├── browser_tabs/               # List, switch, open & close browser tabs
    │       │   ├── mod.rs
    │       │   ├── args.rs
    │       │   ├── executor.rs
    │       │   ├── output.rs
    │       │   ├── error.rs
    │       │   └── tests.rs
    │       ├── browser_navigate/           # Navigate to URL, back, forward & reload
    │       │   ├── mod.rs
    │       │   ├── args.rs
    │       │   ├── executor.rs
    │       │   ├── output.rs
    │       │   ├── error.rs
    │       │   └── tests.rs
    │       ├── browser_snapshot/           # Page text + interactive accessibility tree (`[e1]..[eN]` refs) + optional screenshot
    │       │   ├── mod.rs
    │       │   ├── args.rs
    │       │   ├── executor.rs
    │       │   ├── output.rs
    │       │   ├── error.rs
    │       │   └── tests.rs
    │       ├── browser_click/              # Click/focus/toggle an element ref (`[eN]`) + optional key press
    │       │   ├── mod.rs
    │       │   ├── args.rs
    │       │   ├── executor.rs
    │       │   ├── output.rs
    │       │   ├── error.rs
    │       │   └── tests.rs
    │       ├── browser_fill/               # Batch form-filling (`[{ ref, value }]`) with `profile.json` autofill
    │       │   ├── mod.rs
    │       │   ├── args.rs
    │       │   ├── executor.rs
    │       │   ├── output.rs
    │       │   ├── error.rs
    │       │   └── tests.rs
    │       └── browser_scroll/             # Scroll page or element ref (`up`, `down`, `top`, `bottom`)
    │           ├── mod.rs
    │           ├── args.rs
    │           ├── executor.rs
    │           ├── output.rs
    │           ├── error.rs
    │           └── tests.rs
    │
    ├── mcp/                                # Unified Model Context Protocol client & inbound connector bridge (non-mobile `#[cfg]`)
    │   ├── mod.rs
    │   ├── client.rs                       # MCP `initialize`, `tools/list` & `tools/call` session handshake
    │   ├── transport.rs                    # `stdio` subprocess & HTTP transports
    │   ├── inbound/                        # Messaging notifications, allowlists & inbound `chn_<ULID>` routing
    │   │   ├── mod.rs                      # Inbound MCP listener and reserved reply tool
    │   │   └── routing.rs                  # Durable conversation binding and message deduplication
    │   └── registry.rs                     # Auto-registration into `mcp_tools.servers.<mcp_id>`
    │
    ├── session/                            # Core agent runner & session bundle persistence (Work, Connector & AI Research modes)
    │   ├── mod.rs
    │   ├── lifecycle.rs                    # Session state machine (`Idle`, `Running`, `Paused`, `Done`, `Failed`)
    │   ├── store/                          # Atomic bundle persistence under `~/.operon/sessions/`
    │   │   ├── mod.rs
    │   │   ├── work.rs                     # `sessions/work/` & `sessions/connectors/<connector-id>/` bundle helpers
    │   │   ├── research.rs                 # `sessions/research/<res-id>/<res-id>.json` & `sources`
    │   │   ├── subagent.rs                 # Isolated `<subagent-session-id>.json` logs
    │   │   ├── media.rs                    # `<media-id>.media` binary attachment storage
    │   │   └── history.rs                  # Rollback truncation + bookmark reconciliation, `fork` & `like`/`dislike`
    │   └── runner/                         # Agent turn loop & runtime orchestration
    │       ├── mod.rs
    │       ├── loop_impl.rs                # Turn execution cycle & streaming dispatch
    │       ├── prompt.rs                   # `initial_snapshot` assembly (Work `SOUL.md`/`AGENTS.md`, Chrome tab/autofill context & Research prompt + tool filter)
    │       ├── citations.rs                # AI Research `session.sources` URL dedup, sequential `[n]` & `[[n]]` validation
    │       ├── compaction.rs               # Runner hook: pre-turn `95%` check, calls `context::compaction`, resets `ReadLedger` & persists
    │       ├── tool_dispatch.rs            # `PermissionEvaluator` gate + `Dispatcher` execution
    │       ├── work_spans.rs               # Live `Working... Ns` / `Worked for Ns` span lifecycle
    │       ├── subagent.rs                 # Isolated child worker execution (`subagent` stripped)
    │       ├── commands.rs                 # Inbound `Approve`, `Deny`, `AskResponse` & `Cancel` handling
    │       └── http.rs                     # Streaming HTTP/SSE transport
    │
    └── cron/                               # Scheduled jobs & heartbeats (non-mobile `#[cfg]`)
        ├── mod.rs
        ├── scheduler.rs                    # `config/cron.json` runner spawning isolated `wrk_<ULID>` sessions
        └── delivery.rs                     # Post-run delivery via configured `connector_id` / `target_id`
```

#### Internal Structure of `crates/operon-bridge/`

`crates/operon-bridge/` is a pure, thin transport and routing layer over `operon-rs` (containing zero direct `~/.operon/` file I/O, LLM logic, or global session statics; see `docs/RPC-AND-TRANSPORTS.md`):

```text
crates/operon-bridge/
├── Cargo.toml                              # Depends on `operon-rs`, `serde`, `serde_json`, `thiserror` (+ async WS/tokio runtime)
└── src/
    ├── lib.rs                              # `RpcRouter` + `BridgeState` (active session `cmd_tx` map, `pending_reverse_calls`, engine handle)
    ├── bin/
    │   └── operon.rs                       # Headless daemon binary (`--stdio`, `--host desktop|vscode`, & Chrome `--native-messaging`)
    ├── protocol.rs                         # Strict JSON-RPC 2.0 Request / Response / Notification / Error codes (`-32700`..`-32004`)
    ├── transport.rs                        # `RpcSink` async trait (stdio, Chrome Native Messaging, Tauri Mobile events, WebRTC DataChannel)
    │
    ├── handlers/                           # Thin JSON <-> `operon-rs` adapters (dot-namespaced methods)
    │   ├── mod.rs                          # Method router (`system.*`, `session.*`, `approval.*`, `settings.*`, `provider.*`, `sync.*`, `remote.*`)
    │   ├── session.rs                      # `list`, `get`, `create`, `send`, `cancel`, `rollback`, `fork`, `feedback`, `rename`, `pin`, `archive`, `delete`
    │   ├── approval.rs                     # `approval.respond` & `ask.respond` -> forwards `SessionCommand` to target `session_id`
    │   ├── settings.rs                     # `config`, `profile`, `permissions`, `mcp`, `cron`, `memory` CRUD -> `operon-rs`
    │   ├── provider.rs                     # `provider.list` & `provider.discover`
    │   ├── sync.rs                         # `auth.status`, `auth.signin`, `auth.signout` & `sync.now`
    │   └── remote.rs                       # `remote.devices`, `remote.connect`, `remote.disconnect`, `remote.status`
    │
    ├── host/                               # Host-provided capability bridges & streaming event pump
    │   ├── mod.rs
    │   ├── browser_bridge.rs               # Implements `operon_rs::tools::browser::BrowserHost` via reverse-RPC (`browser.call` / `browser.result`)
    │   ├── desktop_cdp.rs                  # Chromium CDP host for Desktop/VS Code browser automation
    │   ├── voice.rs                        # Native desktop voice dictation bridge
    │   └── event_pump.rs                   # Forwards `SessionEvent` & `storage.changed` over `RpcSink` + wakes real-time Drive sync
    │
    └── remote/                             # Zero-Server P2P WebRTC Remote Control (`str0m` DataChannel + Firebase RTDB signaling)
        ├── mod.rs                          # Firebase config resolution, remote transport metadata & E2E tests
        ├── protocol.rs                     # Shared `RemoteDeviceInfo` & DataChannel wire frames
        ├── ice.rs                          # Non-Trickle (`GATHER_ONCE`) LAN + multi-STUN + Desktop UPnP (`igd-next`) gatherer
        ├── webrtc.rs                       # Pure-Rust `str0m` DTLS/SCTP DataChannel session loop
        ├── signaling.rs                    # Firebase RTDB presence & transient SDP signaling with `DataChannelOpen` SSE teardown
        ├── client.rs                       # Mobile Remote Cockpit client (discovers hosts + proxies Work JSON-RPC over P2P)
        └── host.rs                         # Desktop / VS Code host (adaptive REST poll, answers P2P offers & streams events back)
```

### 2. Shared Frontend (`apps/ui/`) vs. Repo Assets (`assets/`)

* **Strict Asset Separation:**
  * Root `assets/` contains repository-level branding and packaging media (`logo.svg`, `logo_background.svg`, `logo.png`).
  * `apps/ui/src/assets/` contains runtime UI graphics (`logo.svg` and UI icons).
* **Feature-Sliced TypeScript Layout:**
  * `apps/ui/src/ts/shared/` holds cross-cutting transport and host infrastructure (`host.ts`, `rpc.ts`, `types.ts`) with a single `RpcClient` initialized once in `app.ts` via `initRpc(host)`.
  * Feature modules (`left-sidebar/`, `main-content/`, `right-sidebar/`, `settings/`, etc.) import `getRpc()` from `../shared/rpc.js` inside their own `ipc.ts` rather than creating per-feature transports.
* **Self-Contained `apps/ui/dist/` Output:**
  * `apps/ui/package.json` compiles `apps/ui/src/ts/` into `apps/ui/dist/js/` and copies `apps/ui/src/index.html`, `apps/ui/src/css/`, and `apps/ui/src/assets/` into `apps/ui/dist/`.

### 3. Host Shells (`apps/`)

* **`apps/tauri/src-tauri/`:** Single Tauri v2 crate for Desktop and Mobile (`#[cfg(mobile)]` calls `operon_bridge::RpcRouter` over Tauri IPC; `#[cfg(not(mobile))]` spawns `operon --stdio` via `DaemonBridge`). Embeds `../../ui/dist` at build time.
* **`apps/vscode/`:** Node extension host (`extension.ts`) that spawns `operon --stdio`, bridges IDE capabilities, and serves `ui/` (with `../ui/dist` dev fallback) inside a strict-CSP Webview.
* **`apps/chrome/`:** MV3 side-panel extension that loads `ui/` (staged from `apps/ui/dist/` because Chromium forbids `../` traversal outside the extension root) and connects to `operon --native-messaging` via `dev.operon.host`.

## Build & Run Workflows

1. **Build & stage all surfaces:** `node scripts/build-all.mjs`
2. **Desktop (Tauri):** `scripts\run-desktop.bat` (or `node scripts/run-desktop.mjs`)
3. **Mobile (Android via Tauri):** `scripts\run-mobile.bat` (builds APK first, then installs & launches if a USB-debugging device is connected; pass `--release` for a debug-signed 6.1 MB release APK)
4. **VS Code Extension:** Press `F5` (**Run Operon VS Code Extension** in `.vscode/launch.json`)
5. **Chrome Extension:** `scripts\run-chrome.cmd` (loads `apps/chrome` via Chrome CDP `Extensions.loadUnpacked` and registers `dev.operon.host`)
