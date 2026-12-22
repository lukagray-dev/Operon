<div align="center">

<img src="assets/logo.svg" width="90" alt="Operon" />

# **Operon**

[![Rust](https://img.shields.io/badge/Rust-operon--rs-orange?style=flat-square&logo=rust)](https://www.rust-lang.org/)
[![Tauri](https://img.shields.io/badge/Tauri-v2-blue?style=flat-square&logo=tauri)](https://tauri.app/)
[![WebRTC](https://img.shields.io/badge/WebRTC-str0m_P2P-red?style=flat-square)](https://github.com/algesten/str0m)
[![License](https://img.shields.io/badge/License-AGPL--3.0-green?style=flat-square)](./LICENSE)

*Local-first, zero-bloat AI web research, autonomous agent workstation, IDE agent & browser co-pilot.*  
*Autonomous AI without feeling like you're administering a Linux server—no Node.js runtime, no persistent local control ports, and no paid cloud relays.*

</div>

<div align="center">

<table align="center">
  <thead>
    <tr>
      <th align="center"><b>Operon (Mobile)</b></th>
      <th align="center"><b>Operon for Desktop</b></th>
    </tr>
  </thead>
  <tbody>
    <tr>
      <td align="center" valign="middle">
        <a href="assets/screenshots/Operon%20Mobile.mp4" target="_blank" rel="noopener noreferrer">
          <img src="assets/screenshots/Operon%20Mobile.jpg" height="480" alt="Operon Mobile App" />
        </a>
      </td>
      <td align="center" valign="middle">
        <a href="assets/screenshots/Operon%20Desktop.mp4" target="_blank" rel="noopener noreferrer">
          <img src="assets/screenshots/Operon%20Desktop.png" height="480" alt="Operon Desktop App" />
        </a>
      </td>
    </tr>
  </tbody>
</table>

</div>

<br/>

> [!CAUTION]  
> **Fun fact**: In genetics, an *operon* is a cluster of genes controlled by a single promoter—working together to get things done with zero wasted overhead. Sound familiar?

## **What is Operon?**

**Operon** unifies AI web research, autonomous desktop/IDE agent workflows, remote mobile control, and browser automation into one cohesive ecosystem built without heavy backend servers, bloated frameworks, or vendor lock-in.

All four surfaces share a single Rust core engine (`operon-rs`), a thin JSON-RPC 2.0 bridge (`operon-bridge`), one pure static TypeScript UI bundle (`apps/ui/`), and your local `~/.operon/` profile, memory, and session history.

- **Operon Mobile (Android & iOS)**: AI Research companion and remote cockpit. Syncs Work sessions via Google Drive `appDataFolder` and connects peer-to-peer to online Desktop & VS Code instances over encrypted `str0m` WebRTC DataChannels.
- **Operon for Desktop (Windows, macOS, Linux)**: Autonomous agent workstation and AI Research hub with shell/filesystem execution, persistent Markdown memory, scheduled heartbeats/cron jobs, and unified MCP connectors (with optional inbound allowlists).
- **Operon for VS Code**: Developer-focused IDE agent powered by the exact same shared Rust core, scoped to codebase context, inline edits, and terminal workflows.
- **Operon for Chrome (MV3 Extension)**: Autonomous browser co-pilot communicating via Native Messaging (`--native-messaging`) for live tab inspection, navigation, DOM snapshots, clicking, filling, and scrolling.

## **Why Operon?**

Most AI agent suites split your workflow across heavy Electron wrappers, fragmented Python/Node servers, and cloud hosted sandboxes that lock up your history and eat hundreds of megabytes of RAM sitting idle.

When designing Operon, two architectural goals became non-negotiable:

1. **Zero Bloat & Instant Performance**: By building the engine in **Rust** (`operon-rs`), hosting UIs in **Tauri v2** native OS WebViews, and compiling the shared frontend (`apps/ui/`) as pure static WebUI, Operon stays fast, lightweight, and dependency-lean.
2. **Local-First Privacy & Single-Owner Control**: Your `~/.operon/` workspace, memory (`SOUL.md`, `MEMORY.md`), and session transcripts live on disk using atomic `.tmp-<uuid>` → `sync_all()` → `rename` writes. Cross-device sync is optional and goes straight to your private Google Drive `appDataFolder`, and remote mobile control uses zero-server P2P WebRTC (`str0m`) where Firebase RTDB is used strictly for ephemeral SDP signaling.

| Common Agent Friction | How Operon Handles It |
| --- | --- |
| **CLI-only setup & runtime bloat** (Node.js/Python required just to launch) | **Install-and-go native apps** powered by a single compiled Rust core (`operon-rs`), Tauri v2 native OS WebViews, and a zero-framework static UI. |
| **Exposed localhost WebSockets** | **No persistent local HTTP/WebSocket control port.** Desktop & VS Code use `stdin`/`stdout` JSON-RPC (`--stdio`), Mobile runs in-process, and Chrome uses Native Messaging. |
| **Update breakage & fragile migrations** | **Atomic plain-JSON & Markdown storage** (`.tmp-<uuid>` → `sync_all()` → `rename`) with per-file locks and `.conflict-<ts>` Drive sync backups. |
| **Unvetted tools & broad filesystem access** | **5-step centralized `PermissionEvaluator`** with canonical path containment, `memory/` isolation, fail-closed unknown tools, and 3-choice out-of-bounds directory prompts. |
| **Single-machine lock-in or paid cloud relays** | **Zero-server ecosystem.** Optional Google Drive `appDataFolder` sync and encrypted peer-to-peer `str0m` WebRTC DataChannels for Mobile remote control. |
| **Context bloat & vendor lock-in** | **Token-disciplined by default.** Raw-text tool outputs, 1,000-line `read_files` cap, 10k-char shell truncation, on-demand MCP loading, isolated `sub_<ULID>.json` subagents, and 13 built-in BYOK providers (including local Ollama & custom endpoints). |

<details>
<summary><b>How does Operon compare to OpenClaw, PicoClaw, and hosted agents?</b></summary>

Different tools make different architectural bets:

- **Lightweight CLI/gateway clones (OpenClaw, PicoClaw, ZeroClaw, etc.):** Great if you want a headless terminal/server daemon, embedded hardware support, or to manage Node.js/config files and reverse proxies yourself. Operon instead focuses on an install-and-go native GUI across Desktop, Mobile, VS Code, and Chrome with zero persistent local control ports.
- **Hosted cross-device agents:** Convenient when someone else hosts your sync and relay layer, usually for a monthly subscription. Operon stores no user profiles, sessions, or API keys on any backend database—sync runs directly through your own Google Drive `appDataFolder` and remote control uses encrypted P2P WebRTC.
- **MCP ecosystem:** Operon works with existing `stdio`/HTTP MCP servers via `config/mcp.json`, and is planning **O-Hub** (under `O-Hub/`) for free, local, zero-toolchain Rust MCP connectors and skills.

</details>

## **System Architecture**

Operon enforces a strict linear dependency graph. Zero domain logic in the bridge, zero transport awareness in `operon-rs`, and direct `serde` type passthrough to the UI:

```mermaid
flowchart TB
    subgraph HOSTS["Host Shells"]
        direction LR
        TD["Tauri Desktop<br/>(operon --stdio)"]
        TM["Tauri Mobile<br/>(in-process IPC)"]
        VSC["VS Code Webview<br/>(operon --stdio)"]
        CHR["Chrome MV3 Side<br/>(Native Msg)"]
    end

    subgraph BRIDGE["crates/operon-bridge (RpcRouter + BridgeState)"]
        direction TB
        B_PROTO["protocol.rs<br/>Strict JSON-RPC 2.0 envelopes"]
        B_TRANS["transport.rs<br/>RpcSink async frame writer"]
        B_HAND["handlers/<br/>Thin adapters -> operon-rs"]
        B_HOST["host/<br/>event_pump + browser_bridge"]
        B_REM["remote/<br/>P2P str0m WebRTC + Firebase signaling"]
    end

    CORE["crates/operon-rs<br/>(Zero transport awareness)"]

    TD --> BRIDGE
    TM --> BRIDGE
    VSC --> BRIDGE
    CHR --> BRIDGE
    BRIDGE --> CORE
```

## **System Capabilities & Technical Specifications**

| Domain | Subsystem | Capabilities & Core Mechanics | Underlying Engine | Transport / Storage | Cloud Storage |
| --- | --- | --- | --- | --- | --- |
| **Operon Research** | **Grounded Web Research (`res_<ULID>`)** | Completely isolated from `fs_tools`, shell, memory writes, and MCP. Deduplicates URLs, tracks session-wide sequential `[1]..[n]` indices, validates `[[n]]` citations, and strips hallucinated markers. | `web_search`, `web_fetch`, `ask_question`, SSRF guard | JSON-RPC 2.0 + `sessions/research/` | Drive `appDataFolder` |
| **Operon Work** | **Filesystem Tools (`fs_tools`)** | Range reads (1,000-line cap, binary guard, `ReadLedger`), depth `1..=10` `list_dir`, `glob_search`, `grep_search` (10 MiB cap), batch `write_file`, 6-pass fuzzy `edit_file`, and `view_media` (20 MiB cap). | `globset`, `ignore::WalkBuilder`, `apply_sequential_edits` | `allowed_directories` guarded | Workspace local-only |
| | **Persistent Memory (`memory_*`)** | Isolated `~/.operon/memory/` store (`SOUL.md`, `MEMORY.md`, `<topic>.md`). Reuses pure-Rust `grep_search` engine for `memory_search`; strictly blocked from `fs_tools`. | `memory_list`, `read`, `search`, `write`, `edit`, `delete` | Canonical path containment | Drive `appDataFolder` |
| | **Shell, Plans & Subagents** | Stateless `run_command` (non-mobile `#[cfg]`, `1..=300s`, 10k-char cap), turn-scoped `/plan` (`create_plan` → `<workspace_dir>/.operon/`), `todo_*`, and isolated `sub_<ULID>.json` child runners (`MAX_SUBAGENT_ITERATIONS = 25`). | `session::runner::subagent`, `session_tools/*` | `sessions/work/<id>/` | Drive `appDataFolder` |
| | **Browser Automation** | Tab listing/switching, HTTP/HTTPS navigation, DOM/tree snapshots (up to 50,000 chars + optional PNG screenshot), click, fill, and scroll. | `BrowserHost` reverse-RPC (`browser.call` / `browser.result`) | Chrome Native Messaging / Desktop CDP | None |
| **LLM & Context** | **13 UI Providers & SSE** | Shared `OpenAiCompatDialect` (OpenAI, OpenRouter, Groq, DeepSeek, Mistral, Moonshot, Qwen, Nvidia, HuggingFace, Ollama, Custom), native Anthropic `/v1/messages`, and Google Gemini `:streamGenerateContent?alt=sse`. | `context/normalize/`, `ProviderCapabilities` | HTTPS / SSE | Plain-JSON BYOK in `profile.json` |
| | **Token Tracking & Compaction** | Provider-first usage accounting with `bpe-openai` (`o200k_base`/`cl100k_base`) fallback; non-destructive sliding compaction bookmark at **95%** context window. | `context/token_tracker/`, `context/compaction/` | `active_from_message_index` | Drive `appDataFolder` |
| **Security & Sync** | **5-Step `PermissionEvaluator`** | Exemptions → `tools_enabled` kill switch → directory boundary check (3-choice Out-of-Bounds prompt: *Allow & Add*, *Allow Once*, *Deny*) → `allow`/`ask`/`deny` rule → dispatch. | `policy/evaluator.rs`, `path_guard.rs`, `approval.rs` | `config/permissions.json` | Drive `appDataFolder` |
| | **Cross-Device Sync & P2P Remote** | Atomic `.tmp-<uuid>` writes, 150ms debounced `notify` watcher, SHA-256 + timestamp diffing to Drive `appDataFolder` (`.conflict-<ts>` backups), and `str0m` WebRTC P2P control. | `sync/drive.rs`, `sync/oauth.rs`, `remote/webrtc.rs` | Drive API + `str0m` DTLS/SCTP | `appDataFolder` + Ephemeral SDP |

## **Monorepo Layout**

```text
Operon/
├── crates/
│   ├── operon-rs/                  # Core engine (zero transport awareness)
│   │   └── src/
│   │       ├── events/             # Bidirectional SessionEvent, SessionCommand & WorkSpan ticks
│   │       ├── providers/          # Provider enum, catalog, discovery & SecretString credentials
│   │       ├── config/             # ~/.operon/ paths, atomic I/O, notify watcher & JSON schemas
│   │       ├── sync/               # device.local.json, Google OAuth PKCE & Drive appDataFolder sync
│   │       ├── policy/             # 5-step PermissionEvaluator, path_guard & approval routing
│   │       ├── context/            # 13-provider SSE normalization, token tracker & compaction
│   │       ├── session/runner/     # Turn loop, prompt assembly, subagents & tool dispatch
│   │       └── tools/              # fs/, memory/, shell/, session_tools/ (todo, plan, mcp) & browser/
│   └── operon-bridge/              # Thin JSON-RPC 2.0 router & `operon` daemon binary
│       └── src/
│           ├── bin/operon.rs       # Headless daemon (--stdio, --host, --native-messaging)
│           ├── protocol.rs         # Strict JSON-RPC 2.0 envelopes & error codes
│           ├── transport.rs        # RpcSink async frame writer trait
│           ├── handlers/           # session, approval, settings, provider, sync, remote
│           ├── host/               # event_pump, browser_bridge, desktop_cdp & voice
│           └── remote/             # str0m WebRTC, Non-Trickle ICE + UPnP & Firebase RTDB signaling
├── apps/
│   ├── tauri/                      # Desktop & Mobile shells (Tauri v2)
│   ├── vscode/                     # VS Code Extension
│   ├── chrome/                     # Chrome / Edge MV3 Side Panel Extension
│   └── ui/                         # Shared static TypeScript + HTML + CSS bundle (Liquid Glass)
├── assets/                         # Brand assets (logo.svg, screenshots/)
├── docs/                           # Architecture, storage, RPC, UI & security specs
├── O-Hub/                          # Planned marketplace for free, local Rust MCP connectors & skills
├── scripts/                        # Cross-surface build, runners & Native Messaging setup
└── tests/                          # E2E RPC daemon & script tests

```

## **Canonical Storage Layout (`~/.operon/`)**

All state lives in `~/.operon/` (or app-private storage on Android/iOS) and is bootstrapped idempotently on first launch:

```text
~/.operon/
├── index.json                      # Global session manifest for fast sidebar & sync diffing
├── config/
│   ├── profile.json                # Google OAuth metadata, BYOK API keys, defaults & autofill
│   ├── config.json                 # UI fonts, default workspace (~/.operon/workspace), sync flags
│   ├── permissions.json            # Tool policies & cross-OS allowed_directories
│   ├── mcp.json                    # Unified stdio/HTTP MCP connectors & optional inbound allowlist
│   └── cron.json                   # Scheduled jobs, heartbeats & last_run_at timestamps
├── memory/                         # Isolated memory_* store (SOUL.md, MEMORY.md, <topic>.md)
├── workspace/                      # Default local working dir (local-only, never synced)
└── sessions/
    ├── research/<res-id>/          # AI Research threads & .media attachments
    ├── work/<session-id>/          # Work sessions, sub_<ULID>.json logs & .media attachments
    └── connectors/<id>/<chn-id>/   # Allowlisted inbound MCP connector sessions (+ inbound.json)

```

## **Getting Started**

### Prerequisites

- **Node.js**: v24+ ([nodejs.org](https://nodejs.org/))
- **Rust & Cargo**: Latest stable toolchain ([rustup.rs](https://rustup.rs/))
- **Tauri CLI v2**: `cargo install tauri-cli --version "^2.0"`
- **Android Studio / SDK**: Required for building **Operon Mobile** (Android)

### Environment Variables

OAuth and Firebase signaling metadata are supplied via environment variables (or a gitignored `.env` file) and compiled via `option_env!`:

```env
OPERON_GOOGLE_CLIENT_ID=...
OPERON_GOOGLE_CLIENT_SECRET=...
OPERON_FIREBASE_API_KEY=...
OPERON_FIREBASE_DATABASE_URL=...
```

### Build & Run

```bash
# Build all targets
node scripts/build/build-all.mjs

# Run individual surfaces
node scripts/dev/run-desktop.mjs
node scripts/dev/run-mobile.mjs
node scripts/dev/run-chrome.mjs

# Register Chrome Native Messaging host (dev.operon.host)
node scripts/tools/register-chrome-host.mjs
```

### Verification & Test Suite

```bash
# Rust lint & tests across workspace
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace --all-targets
# Shared UI (apps/ui)
npm run typecheck && npm test && npm run build
# VS Code Extension (apps/vscode)
npm run typecheck && npm test && npm run build
# E2E RPC & script smoke tests
node --test tests/e2e-rpc.mjs tests/scripts.test.mjs
```

## **License & Contributing**

Operon is licensed under the **GNU Affero General Public License v3.0 (AGPLv3)**. See [LICENSE](./LICENSE) for full terms.

Contributions are welcome! Before submitting major architectural changes, new RPC methods, or tool additions, please review the specifications in [`docs/`](./docs) and open an issue for alignment.

---

<div align="center">

<br/>

Built by **Luka Gray**  
*"Local-first, zero-bloat intelligence—strictly under your control."*  
**[GitHub](https://github.com/lukagray-dev) • [Instagram](https://www.instagram.com/lukagray.official) • [Email](mailto:heylukagray@gmail.com)**

<br/>

</div>
