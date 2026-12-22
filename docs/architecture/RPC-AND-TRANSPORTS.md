# Operon JSON-RPC 2.0 & Transports Specification

This document defines the canonical wire protocol, framing transports across all four host shells (`Desktop`, `Mobile`, `VS Code`, `Chrome`), bidirectional streaming notifications, reverse-RPC host capability calls (`BrowserHost`), dot-namespaced RPC methods, and P2P WebRTC Remote Control architecture implemented in **`crates/operon-bridge`**.

---

## 1. Architectural Role & Crate Boundary (`crates/operon-bridge`)

`crates/operon-bridge` is a **pure, thin transport and routing layer** sitting between the four host shells (`apps/tauri`, `apps/vscode`, `apps/chrome`) and the self-contained `crates/operon-rs` core engine:

```text
┌─────────────────┬───────────────────┬────────────────────┬──────────────────┐
│  Tauri Desktop  │   Tauri Mobile    │  VS Code Webview   │  Chrome MV3 Side │
│ (operon --stdio)│ (in-process IPC)  │  (operon --stdio)  │  (Native Msg)    │
└────────┬────────┴─────────┬─────────┴─────────┬──────────┴────────┬─────────┘
         │                  │                   │                   │
         └──────────────────┴─────────┬─────────┴───────────────────┘
                                      ▼
                     crates/operon-bridge (`RpcRouter` + `BridgeState`)
                      ├── protocol.rs   (Strict JSON-RPC 2.0 envelopes)
                      ├── transport.rs  (`RpcSink` async frame writer)
                      ├── handlers/     (Thin adapters -> `operon-rs`)
                      ├── host/         (`event_pump` + `browser_bridge`)
                      └── remote/       (P2P `str0m` WebRTC + Firebase signaling)
                                      │
                                      ▼
                        crates/operon-rs (Zero transport awareness)
```

### Core Engineering Rules

1. **Zero Domain Logic in the Bridge:** `operon-bridge` never reads/writes `~/.operon/` directly, never runs `notify` watchers, never embeds Markdown renderers or native OS dialogs, and never calls LLM HTTP endpoints directly. Every domain operation delegates to `operon-rs`.
2. **Zero Global Session Statics:** Active sessions are tracked inside `BridgeState` (`Arc<RwLock<HashMap<SessionId, SessionHandle>>>`), never in process-global `static` variables—allowing multiple concurrent sessions, subagents, channels, and cron jobs without interference.
3. **Non-Blocking Concurrent Dispatch:** Every incoming JSON-RPC request spawns its own async task (`tokio::spawn`) so long-running LLM turns never block `session.cancel`, `approval.respond`, `ask.respond`, or sidebar queries.
4. **Logs Strictly on `stderr`:** All `tracing` diagnostic logs in the `operon` daemon binary write exclusively to `stderr` so `stdout` carries 100% pure JSON-RPC frames.

---

## 2. Wire Protocol (Strict JSON-RPC 2.0)

All transports exchange UTF-8 JSON conforming strictly to **JSON-RPC 2.0** (mirrored in TypeScript by [apps/ui/src/ts/shared/types.ts](file:///d:/Operon/apps/ui/src/ts/shared/types.ts)):

### 2.1 Four Message Shapes

1. **Client $\rightarrow$ Bridge Request** (expects exactly one matching `id` Response):

   ```json
   {
     "jsonrpc": "2.0",
     "id": 1,
     "method": "session.send",
     "params": {
       "session_id": "wrk_01J9X9A1B2C3D4E5F6G7H8J9K0",
       "text": "Inspect Cargo.toml and fix clippy warnings."
     }
   }
   ```

2. **Bridge $\rightarrow$ Client Response** (always includes `"jsonrpc": "2.0"` and matching `id`, with `result` XOR `error`):

   ```json
   {
     "jsonrpc": "2.0",
     "id": 1,
     "result": { "accepted": true }
   }
   ```

3. **Bridge $\rightarrow$ Client Notification** (no `id`; fire-and-forget streaming events):

   ```json
   {
     "jsonrpc": "2.0",
     "method": "session.event",
     "params": {
       "session_id": "wrk_01J9X9A1B2C3D4E5F6G7H8J9K0",
       "event": { "type": "TextDelta", "text": "I'll inspect " }
     }
   }
   ```

   *(Incoming client notifications without an `id` never produce a response frame.)*

4. **Bridge $\rightarrow$ Host Reverse-RPC Request** (server-initiated request requiring a correlated reply back to the daemon, e.g., Chrome extension `BrowserHost` calls):

   ```json
   {
     "jsonrpc": "2.0",
     "id": "rev_01J9X9Z0...",
     "method": "browser.call",
     "params": {
       "tool": "browser_snapshot",
       "args": { "include_screenshot": false }
     }
   }
   ```

### 2.2 Error Codes

| Code | Meaning | When Returned |
| :--- | :--- | :--- |
| `-32700` | **Parse error** | Malformed JSON payload |
| `-32600` | **Invalid Request** | Missing `"jsonrpc": "2.0"` or empty `method` |
| `-32601` | **Method not found** | Unrecognized RPC method name |
| `-32602` | **Invalid params** | `serde_json` failed to deserialize typed method params |
| `-32603` | **Internal error** | Unexpected runtime/I/O failure inside `operon-bridge` or `operon-rs` |
| `-32001` | **Permission denied** | Hard policy block or unauthorized remote action |
| `-32002` | **Authentication required** | Google OAuth sign-in or token refresh required |
| `-32003` | **Provider / Upstream error** | Missing BYOK key, HTTP 401/429, or upstream LLM failure |
| `-32004` | **Remote host offline** | Selected Desktop/VS Code device is unreachable on relay |

---

## 3. Transport Implementations Across the Four Host Shells

`crates/operon-bridge/src/transport.rs` defines one unified `RpcSink` async trait (backed by an `Arc<Mutex<...>>` writer per active connection so concurrent tasks never interleave frames). Each host surface adapts to it without changing UI or engine code:

### 3.1 Desktop (`apps/tauri` `#[cfg(not(mobile))]`)

* **Framing:** Newline-delimited JSON lines (`<json>\n`) over child-process `stdin` / `stdout` (`operon --stdio`).
* **Host Shell:** `DaemonBridge` in `apps/tauri/src-tauri/src/daemon.rs` spawns `operon --stdio` lazily (located next to `operon-desktop` or on `PATH`), writes compact single-line requests (`\r`/`\n` stripped), and forwards unsolicited `session.event` / `storage.changed` notifications to the WebView via Tauri events while resolving `rpc_call` commands by matching `id`.
* **Zero Open Local Ports:** No localhost HTTP or WebSocket server is ever opened.

### 3.2 Mobile (`apps/tauri` `#[cfg(mobile)]`)

* **Framing:** Direct in-process call (`operon_bridge::RpcRouter`) compiled into `apps/tauri/src-tauri` (Android `.so` / iOS staticlib) because mobile OS sandboxes restrict spawning child binaries.
* **Host Shell:** `#[tauri::command] async fn rpc_call(...)` passes JSON-RPC payloads directly to `RpcRouter`, while the Mobile `RpcSink` emits streaming notifications via `app_handle.emit("operon:rpc", json_str)`.
* **Local Capability Scope:** Locally runs **AI Research** (`mode == "research"`) only; Desktop-only `operon-rs` modules (`tools::shell`, `tools::browser`, `mcp`, `cron`) are compiled out via `#[cfg(not(any(target_os = "android", target_os = "ios")))]`. Work-mode requests target paired Desktop/VS Code instances through `remote::client`.

### 3.3 VS Code (`apps/vscode`)

* **Framing:** Newline-delimited JSON lines over `operon --stdio` spawned by `DaemonClient` (`apps/vscode/src/daemonClient.ts`).
* **Host Shell:** `apps/vscode/src/extension.ts` bridges Webview `postMessage({ type: "operon.rpc", payload })` to `DaemonClient`, resolving request replies by JSON-RPC `id` (`createVsCodeTransport` in `apps/ui/src/ts/shared/rpc.ts`) and forwarding unsolicited streaming notifications to the Webview.
* **IDE Extensions:** Injects the active VS Code workspace folder (`workspace_dir`) and optional editor context (open files, selection, diagnostics) into `session.create` / `session.send` params.

### 3.4 Chrome / Edge MV3 (`apps/chrome`)

* **Framing:** **Chrome Native Messaging** (`operon --native-messaging`, auto-selected when Chrome passes `chrome-extension://<id>/` on argv):
  * Each message is framed as a **4-byte little-endian `u32` payload length** followed by that exact number of UTF-8 JSON bytes.
  * Enforces Chromium's **1 MiB (`1048576` bytes)** per-message ceiling (`MAX_NATIVE_MSG_BYTES`).
* **Native Host Registration:** `scripts/register-chrome-host.mjs` registers `dev.operon.host` pointing to the staged `operon` binary (`apps/chrome/bin/dev.operon.host.json`).
* **Persistent Port (`connectNative`) for Streaming & Reverse-RPC:**
  * One-shot `chrome.runtime.sendNativeMessage` spawns and kills the host process on every call and cannot receive server-pushed events or reverse tool calls.
  * Full agent streaming (`session.event`), file watcher updates (`storage.changed`), and `BrowserHost` reverse calls (`browser.call`) require `apps/chrome/src/background.js` to hold a persistent `chrome.runtime.connectNative("dev.operon.host")` port, correlating `id`-tagged replies, forwarding notifications to the Side Panel UI, and executing incoming `browser.call` requests via `chrome.tabs` / `chrome.scripting` / `chrome.debugger`.

---

## 4. Bidirectional Streaming & Reverse-RPC (`host/`)

### 4.1 Event Pump (`host/event_pump.rs`)

`host/event_pump.rs` reads `operon_rs::events::session::SessionEvent` and `config::watcher` events from `mpsc` channels and emits typed JSON-RPC notifications over `RpcSink`:

| Notification `method` | Payload Highlights | UI Consumer (`apps/ui/`) |
| :--- | :--- | :--- |
| `session.event` (`TextDelta` / `ThinkingDelta`) | `session_id`, `text` | Live Markdown & reasoning stream in `main-content/` |
| `session.event` (`WorkSpanTick` / `WorkSpanClosed`) | `session_id`, `span_id`, `duration_ms`, `before_content_index` | `Working... 1s` $\rightarrow$ `Worked for 12s` pills |
| `session.event` (`ToolCallStart` / `ToolCallArgsReady` / `ToolCallProgress` / `ToolCallResult`) | `session_id`, `call_id`, `name`, `is_error`, `duration_ms` | Expandable tool cards & raw-text previews |
| `session.event` (`TodosUpdated`) | `session_id`, `todos` | Live session checklist sync for Summary Panel & Right Sidebar (`todo_create` / `todo_update`) |
| `session.event` (`ApprovalRequired` / `OutOfBoundsDirPrompt`) | `session_id`, `request_id`, `tool`, `path`, `choices` | Interactive Allow/Deny or 3-choice directory card |
| `session.event` (`AskQuestion`) | `session_id`, `request_id`, `question`, `options` | Multiple-choice card + automatic `"Other"` input |
| `session.event` (`SubagentSpawned` / `SubagentProgress` / `SubagentCompleted` / `SubagentFailed`) | `call_id`, `subagent_session_id`, `title` / `summary` / `error` | Collapsible subagent trace card |
| `session.event` (`CompactionStarted` / `CompactionOccurred`) | `session_id`, `tokens_before`, `tokens_after`, `active_from_message_index` | `"Context Compacted"` divider pill |
| `session.event` (`TokenUsageUpdated` / `TurnComplete` / `Done` / `Cancelled` / `Error`) | `session_id`, token counts, terminal status | Context gauge & idle/cancelled/error state transition |
| `storage.changed` | `paths`, `scopes` (`index`, `config`, `memory`, `session`) | Instant sidebar & Settings refresh across Desktop/VS Code/Chrome |

### 4.2 Reverse-RPC `BrowserHost` Bridge (`host/browser_bridge.rs`)

When `operon-rs` invokes any of the 6 `browser_*` tools (`tools/browser/`), `operon-bridge` selects the backend via `browser_host_for_session_with_target()` using `config.json -> browser.agent_browser_target` (default `"builtin"`):
- **Desktop (`host == "desktop"`):** When `"builtin"` and Tauri spawns `operon --stdio` with `OPERON_HOST_CAPABILITY_BUILTIN_BROWSER=1`, calls route over `ReverseRpcBrowserHost` (`browser.call` -> `rev_<ULID>`) to Tauri's `daemon.rs` and `browser/agent.rs`, which drives the built-in WebView using `operon_rs::tools::browser::dom_script`. When `"external"`, calls route to `DesktopCdpBrowserHost`.
- **Chrome (`--native-messaging` / `host == "chrome"`):** Routes through `ReverseRpcBrowserHost` to `apps/chrome/src/background.js`.
- **VS Code (`host == "vscode"`):** Routes interactive `browser_*` DOM automation to `DesktopCdpBrowserHost` (VS Code's `simpleBrowser.show` has no DOM automation API; `open_links_in` still supports toggling Simple Browser vs External Browser).
- **MCP subprocesses (`stdio`):** Receive `OPERON_BROWSER_TARGET` (`"builtin"` | `"external"`) as a hint unless explicitly overridden in `mcp.json`.

```text
operon-rs (`browser_fill`) ──▶ BrowserBridge::execute()
                                 │  1. Generate `rev_<ULID>` id & register oneshot in `BridgeState.pending_reverse_calls`
                                 │  2. Send `{"jsonrpc":"2.0","id":"rev_...","method":"browser.call","params":{...}}` via `RpcSink`
                                 ▼
                         Chrome `background.js` / Tauri `browser/agent.rs` (or Desktop CDP adapter)
                                 │  3. Execute against active/target tab
                                 │  4. Send `{"jsonrpc":"2.0","id":"rev_...","result":{...}}` (or `error`)
                                 ▼
                         Bridge Reader Loop (`bin/operon.rs`)
                                 │  5. Matches `rev_...` in `pending_reverse_calls` & resolves `oneshot`
                                 ▼
                         operon-rs formats raw-text `ToolResult` & resumes turn
```

---

## 5. Canonical JSON-RPC 2.0 Method Catalog (`handlers/`)

All RPC methods use **lowercase `domain.action`** naming with typed `serde` parameter structs:

### 5.1 System & Host (`handlers/mod.rs`)

* `system.ping` $\rightarrow$ `{ "ok": true, "version": "0.1.0" }`
* `system.info` $\rightarrow$ Returns `operon` daemon version, OS (`windows` | `macos` | `linux` | `android` | `ios`), `~/.operon/` root path, and available capabilities (`has_shell`, `has_browser`, `has_connectors`, `has_remote`).

### 5.2 Sessions & Execution (`handlers/session.rs`)

* `session.list` — Reads `~/.operon/index.json` (supports optional `mode`, `archived`, `query` filters).
* `session.get` — Loads full `<session-id>.json` (or `<subagent-session-id>.json`) bundle for rendering.
* `session.create` — Creates a new `res_<ULID>` (Research) or `wrk_<ULID>` (Work) bundle with `host`, optional `workspace_dir`, `provider`, `model`, and captures `initial_snapshot`.
* `session.send` — Appends user message (plus uploaded `.media` attachments, optional `provider`, `model`, `reasoning_effort`, and `auto_approve`), spawns turn execution on `operon-rs::session::runner`, and registers `cmd_tx` in `BridgeState`.
  * **MCP Slash Selection:** Optional `mcp_server_id` adds that server's tools to the Work session. The executing host resolves the ID and applies the same eligibility checks as `load_mcp_tools` before accepting the prompt. Follow-up prompts reuse the saved selection.
* `session.cancel` — Sends `SessionCommand::Cancel` to the specified `session_id`.
* `session.rollback` — Truncates `session.messages` to target `message_id` (supporting `inclusive` flag), reconciles `active_from_message_index`, prunes orphaned sidecars/sources, and updates `index.json`.
* `session.fork` — Clones a sibling session bundle from a target assistant `message_id` (`forked_from`).
* `session.feedback` — Toggles `"like"` / `"dislike"` / `null` on a target assistant `message_id`.
* `session.move` — Moves a Work session between standalone (`workspace_dir: null`) and a project `workspace_dir`, updating manifest + bundle atomically.
* `session.rename` / `session.pin` / `session.archive` / `session.delete` — Updates manifest/bundle atomically and triggers `storage.changed`.

### 5.3 Workspace Git Helpers (`handlers/session.rs` / `operon-rs`)

* `workspace.branches` — Lists available Git branches and `current_branch` for a given `workspace_dir`.
* `workspace.checkout` — Checks out a target Git `branch` inside `workspace_dir` before dispatching a Work prompt.

### 5.4 Approvals & Clarifications (`handlers/approval.rs`)

* `approval.respond` — Params: `{ session_id, request_id, decision: "allow" | "deny" | "allow_once" | "allow_and_add" }`. Delivers `SessionCommand` to the suspended `session_id` (and persists directory allowlist via `operon-rs` on `"allow_and_add"`).
* `ask.respond` — Params: `{ session_id, request_id, answer }`. Resumes `ask_question` with the selected choice or custom `"Other"` text.

### 5.5 Settings, Permissions, Connectors & Memory (`handlers/settings.rs`)

* `settings.get` — Returns `{ app, profile_redacted, permissions, mcp, cron }`.
* `settings.save_app` / `settings.save_profile` / `settings.save_permissions` / `settings.save_mcp` / `settings.save_cron` — Validates and atomically writes the corresponding `~/.operon/config/*.json` file (preserving cross-OS `allowed_directories`).
* `settings.memory_list` / `settings.memory_read` / `settings.memory_write` / `settings.memory_delete` — Persistent memory inspection & editing scoped to `~/.operon/memory/` for the Settings Memory tab.
* `mcp.test` — Connects to a configured MCP server (`server_id`), runs `initialize` + `tools/list`, and returns `{ ok, message, tools }`.
* `mcp.list` — Returns the executing host's enabled server catalog as `{ servers: [{ server_id, description }] }` for the Work input panel's slash drop-up. `description` is nullable and comes from the server when available. Uses the same catalog as the model's `list_mcp` tool.
* `mcp.browse` — Reads an official MCP Registry page using `{ search, cursor }`. Returns `{ servers, next_cursor }`.
* `mcp.marketplace` — Reads a saved marketplace using `{ source, ref }`. Pass `plugin: { name, url }` to resolve a specific external Git plugin.
* `mcp.install_npm` — Installs a compatible public Registry package using `{ name, identifier, version }`. Returns `{ id, mcp }` with the new disabled connector (plus any discovered `skills`).
* `mcp.install_marketplace` — Installs a saved Git or local marketplace plugin's compatible HTTPS endpoints and/or bundled `skills/` directory using `{ source, ref, name, url? }`. Returns `{ id, mcp }`. Skills-only plugins save with `transport: "skills"`.
* `mcp.discover_skills` — Checks an existing HTTPS connector's origin for `/.well-known/agent-skills/index.json` (v0.2.0) or `/.well-known/skills/index.json` using `{ server_id }`. Downloads verified `skill-md` files into `~/.operon/mcp/installed/<uuid>/skills/`, preserves existing per-skill toggles, and returns `{ ok, mcp, count }`.
* `mcp.import_archive` — Imports an MCP Bundle or plugin ZIP (including skills-only plugins) using `{ data }`, where `data` is the base64-encoded archive. Returns `{ id, mcp }`; `id` identifies the first connector when a plugin ZIP includes several endpoints.
* `mcp.signin` — Runs browser OAuth for a saved desktop HTTP connector using `{ server_id }`.

### 5.6 Providers & Discovery (`handlers/provider.rs`)

* `provider.list` — Lists supported LLM providers, configured status, cached catalog models, and mode `defaults`.
* `provider.discover` — Queries a provider's live `/models` endpoint (via `operon-rs::providers::discovery`) and returns context window + vision/video/reasoning capabilities.

### 5.7 Google OAuth & Drive Sync (`handlers/sync.rs`)

* `auth.status` — Returns signed-in Google account metadata (`sub`, `email`, `name`, `avatar_url`) or `signed_out`.
* `auth.signin` / `auth.signout` — Launches Google OAuth 2.0 PKCE sign-in (storing refresh token in OS Keychain / Keystore) or revokes local tokens.
* `sync.now` — Triggers immediate `appDataFolder` SHA-256 diff & bidirectional sync (`operon-rs::sync::drive`).

### 5.8 Host Shell & Window Controls (Intercepted by Host Shells)

Handled directly by the host shell (`apps/tauri/src-tauri`, `apps/vscode`, `apps/chrome`) before reaching `operon` daemon (and simulated in `mockTransport.ts` under `?mock=1`):

* `window.minimize` / `window.toggle_maximize` / `window.is_maximized` / `window.close` / `window.start_dragging` / `window.exit` / `window.new` — Desktop custom titlebar and multi-window controls (`apps/tauri`).
* `shell.open_external` — Validates `https://` URLs and launches the OS default browser.
* `shell.open_in` — Opens a `workspace_dir` in `vscode`, `antigravity`, `explorer`, or `terminal`.
* `shell.open_settings` — Opens Settings in a dedicated VS Code editor tab or Chrome tab (`{ opened_in_tab: boolean }`).
* `shell.pick_directory` — Launches the native OS folder picker (`{ supported: boolean, path: string | null }`).

### 5.9 Remote Control (`remote/client.rs` & `handlers/remote.rs`)

* `remote.devices` — Reads `/users/{uid}/devices.json` via stateless Firebase RTDB REST `GET` to return all known Desktop, VS Code, and Chrome instances (both `Online` and `Offline`) belonging to the same Google account. Presence keys are host-scoped (`{device_id}_{host}`).
* `remote.connect` / `remote.disconnect` / `remote.status` — Runs the Non-Trickle ICE (`str0m`) SDP Offer/Answer handshake over Firebase RTDB, closes temporary RTDB signaling listeners immediately once `ChannelOpen` fires, cleans signaling nodes, and manages the active P2P session (`transport: "webrtc"`).
* `remote.host_info` — Returns the connected host's `device_id`, `peer_key`, `name`, `host`, `os`, `version`, and `workspace_dir`.
* `remote.request_ui_snapshot` / `remote.ui_sync` — Exchanges `RemoteUiState` (`active_mode`, `active_session_id`, `workspace_dir`, `settings_open`, `active_settings_tab`, `right_sidebar_open`, `right_sidebar_tab`, `origin`, `seq`) for full AnyDesk-style bidirectional UI mirroring with echo suppression.

---

## 6. Zero-Server P2P WebRTC Remote Control (`remote/`)

Per [IDEA.md](file:///d:/Operon/docs/IDEA.md#L34-L42), **encrypted P2P WebRTC DataChannels (`str0m` + `rust-crypto`)** connect **Mobile** directly to **Desktop**, **VS Code**, and **Chrome** with zero relay servers and zero open local ports:

```text
Operon Mobile (`remote/client.rs`)     Firebase Auth/RTDB (/users/{uid})     Desktop / VS Code / Chrome (`remote/host.rs`)
        │                                          │                                       │
        │◄── 1. Exchange Google id_token (signInWithIdp) ─────────────────────────────────►│
        │                                          │                                       │
        │                                          │◄── 2. REST PATCH /devices/{dev_id}_{h}┤ (online=true, host, last_seen_ms)
        │                                          │◄──    ETag REST poll /offer.json ─────┤ (0 persistent Spark connections)
        ├── 3. `remote.devices` (REST GET) ───────►│                                       │
        │◄─ 4. Known Desktop/VS Code/Chrome hosts ─┤                                       │
        │                                          │                                       │
        ├── 5. UDP + STUN gather (~900ms)          │                                       │
        ├── 6. Short-lived SSE + PUT offer ───────►├───► Host detects Offer & gathers     ─┤
        │                                          │◄─── STUN/UPnP Answer SDP ─────────────┤
        │◄─ 7. Answer SDP via SSE ─────────────────┤                                       │
        ├── 8. Close SSE & DELETE signaling node ─►│                                       │
        │                                          │                                       │
        │◄════════════ 9. Direct DTLS/SCTP P2P DataChannel (`str0m` `"operon-rpc"`) ══════►│
        │   • Initial `remote.ui_snapshot` -> Mobile lands on host's exact screen          │
        │   • Full chunked JSON-RPC (Work + Research + Settings + Cron + MCP + Approvals)  │
        │   • Bidirectional `remote.ui_sync` + 15s keepalives + `Bye` graceful close       │
```

* **Zero Extra Login & Strict `$uid` Isolation:** Both devices exchange their existing Google `id_token` via `accounts:signInWithIdp`. RTDB rules (`database.rules.json`) enforce `auth != null && auth.uid === $uid`, validating presence and SDP schemas with zero pairing codes.
* **Multi-Host Presence Keys:** Desktop (`--host desktop`), VS Code (`--host vscode`), and Chrome (`--host chrome`) on one machine share `~/.operon/device.local.json` (`dev_<ULID>`) and register under `{device_id}_{host}` so they never overwrite each other.
* **Spark 100-Connection Protection:** Hosts use REST `PATCH` heartbeats (`25s`) and ETag-cached REST polling (`2s` active / `5s` idle; `0` open Spark sockets while idle). Mobile opens only a short-lived SSE stream during `remote.connect`, closing it immediately on `ChannelOpen`.
* **Non-Trickle ICE + UPnP (`remote/ice.rs`, `remote/webrtc.rs`):** Single self-contained SDP Offer/Answer embeds local host candidates, multi-STUN reflexive (`srflx`) candidates (`stun.l.google.com:19302`, `stun1.l.google.com:19302`, `stun.cloudflare.com:3478`), and Desktop-only UPnP (`igd-next`) UDP mappings. Large JSON-RPC frames are chunked safely along UTF-8 boundaries (`16 KiB` chunks, `8 MiB` cap) via `DcPacket`.
* **Full AnyDesk Control & Routing:** While disconnected, Mobile hides `Work` and exposes a dedicated **`Remote`** sidebar page (below `Connectors`). Once connected, Mobile unlocks `Work`, displays a green border outline around **both** Mobile and Host UIs (`html[data-remote-active="true"]`), and routes `session.*` (Work + Research), `workspace.*`, `viewer.*` (with session-binding & path boundary enforcement), `browser.*` (including live JPEG viewport preview & tap/scroll input), `terminal.*` (with live PTY streaming via `host.event`), `shell.{open_external,open_browser,open_in,open_file,open_diff}` (unless `local_only: true`), `settings.*`, `provider.*`, `mcp.*`, `cron.*`, `side_chat.*`, `approval.respond`, `ask.respond`, and `remote.{ui_sync,request_ui_snapshot,host_info}` directly over the DataChannel. Host-shell calls forward via `host.rpc` reverse-RPC to Tauri Desktop / VS Code / Chrome (`terminal.spawn` & `shell.open_in` gated by `config.sync.remote_allow_terminal_and_apps`). `window.*`, `updater.*`, `shell.open_settings`, `shell.pick_directory`, `auth.*`, `sync.*`, `voice.*`, `system.{ping,info}`, and `remote.{devices,connect,disconnect,status}` stay strictly local.

---

## 7. Current Implementation Baseline vs. Target Upgrade

At the current workspace milestone:
* **Already implemented & tested:**
  * Synchronous JSON-RPC 2.0 envelope validation (`RpcRouter::handle_json_str` returning `-32700`, `-32600`, `-32601` and ignoring notifications without `id`) in [crates/operon-bridge/src/lib.rs](file:///d:/Operon/crates/operon-bridge/src/lib.rs).
  * `operon --stdio` newline-delimited loop and `operon --native-messaging` 4-byte LE framing loop (including `chrome-extension://` argv detection and 1 MiB cap) in [crates/operon-bridge/src/bin/operon.rs](file:///d:/Operon/crates/operon-bridge/src/bin/operon.rs).
  * Host bridges in [apps/tauri/src-tauri/src/lib.rs](file:///d:/Operon/apps/tauri/src-tauri/src/lib.rs), [daemon.rs](file:///d:/Operon/apps/tauri/src-tauri/src/daemon.rs), [apps/vscode/src/daemonClient.ts](file:///d:/Operon/apps/vscode/src/daemonClient.ts), [apps/chrome/src/background.js](file:///d:/Operon/apps/chrome/src/background.js), and [apps/ui/src/ts/shared/rpc.ts](file:///d:/Operon/apps/ui/src/ts/shared/rpc.ts).
* **Next implementation steps in `operon-bridge`:**
  1. Upgrade `bin/operon.rs` from blocking `std::io` to async `tokio::io` + `tokio::spawn` per request and `RpcSink` framing (`protocol.rs`, `transport.rs`).
  2. Wire `BridgeState` and `handlers/*` into `operon-rs`, removing FIFO assumptions in `daemon.rs` / `daemonClient.ts` (correlate by `id` + handle unsolicited notifications) and migrating `apps/chrome/src/background.js` from `sendNativeMessage` to `connectNative`.
  3. Implement `host/event_pump.rs`, `host/browser_bridge.rs`, and `remote/{client,host}.rs`.

---

## 8. Implementation Order & Change Isolation Rules

### 8.1 Recommended Build Order (Layered "Walking Skeleton")

Avoid building all `operon-bridge/handlers/*` before `operon-rs` types exist, and avoid deferring all bridge/UI integration until the entire engine is finished. Build in this sequence:

1. **`operon-rs` Foundation (`error`, `events`, `providers`, `config`):**
   Implement `OperonPaths`, `atomic` I/O, JSON `config::schema`, `bootstrap`, `providers`, and `events::session` (`SessionEvent` / `SessionCommand`) with unit tests so stable Rust types exist first.
2. **`operon-bridge` Async Core Plumbing (`protocol`, `transport`, async `bin/operon`, `host/event_pump`, `system.*`, `settings.*`, `provider.*`):**
   Stand up the async `--stdio` / `--native-messaging` / Tauri Mobile `RpcSink` loop (and upgrade `daemon.rs`, `daemonClient.ts`, `background.js`, and `apps/ui/src/ts/shared/rpc.ts` for `id`-correlated replies + streaming notifications). All 4 host shells can now boot and read/write Settings live.
3. **Vertical Feature Slices (`operon-rs` $\rightarrow$ thin `operon-bridge` handler $\rightarrow$ `apps/ui/`):**
   * **Slice A (Core Chat):** `session/store` + `context` + minimal `session/runner` $\rightarrow$ `handlers/session.rs` $\rightarrow$ streaming chat in UI.
   * **Slice B (AI Research):** `tools/web` + `session/runner/citations.rs` $\rightarrow$ AI Research mode live across Mobile, Desktop, VS Code, and Chrome.
   * **Slice C (Work Tools & Policy):** `policy` + `tools/{fs, memory, shell, session_tools}` $\rightarrow$ `handlers/approval.rs`.
   * **Slice D (Browser Co-Pilot):** `tools/browser` $\rightarrow$ `host/browser_bridge.rs` + `apps/chrome/src/background.js`.
   * **Slice E (Sync, Remote & Automations):** `sync` $\rightarrow$ `remote` $\rightarrow$ `mcp` / `cron`.

### 8.2 Direct Type Passthrough & When to Modify `operon-bridge`

`operon-bridge` **reuses `operon_rs` `serde` structs directly** (`SessionEvent`, `SessionCommand`, `config::schema::*`, session schemas) instead of maintaining duplicate bridge-only DTO structs.

* **Changes that require ZERO edits to `operon-bridge`:**
  * Adding or updating LLM provider adapters, `edit_file` fuzzy matching, compaction logic, `SOUL.md`/`AGENTS.md` prompt assembly, `mcp`, or `cron` internals.
  * Adding a new built-in tool inside `operon-rs/src/tools/` (tools stream generically via `SessionEvent` tool call/result/approval variants).
  * Adding fields to `operon-rs` `Session`, `Config`, or `SessionEvent` structs (passed straight through `serde` to TypeScript).
  * Pure `apps/ui/` styling, layout, Markdown/KaTeX rendering, or `[data-host]` UI changes.
* **Changes that DO require updating `operon-bridge`:**
  * Adding, removing, or renaming a top-level JSON-RPC 2.0 method (`handlers/*`).
  * Introducing a new host-provided reverse-RPC capability (e.g., `BrowserHost` or a future VS Code `IdeHost`).
  * Changing transport framing (`transport.rs`, `bin/operon.rs`) or P2P WebRTC / signaling routing (`remote/*`).
