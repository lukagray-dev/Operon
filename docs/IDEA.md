# Operon: Master Vision Document

Operon unifies real-time AI web research, autonomous desktop/IDE agent workflows, remote mobile control, and browser automation into one cohesive, lightweight ecosystem, built without heavy backend servers, bloated frameworks, or vendor lock-in.

## **Product Lineup**

All products live under the **Operon** umbrella and share a single core engine, user profile, memory, and session history:

| Product Name | Form Factor | Core Capabilities & Role |
| :--- | :--- | :--- |
| **Operon** | **Mobile App** (Android & iOS) | **AI Research Companion + Remote Cockpit.**<br>• **AI Research Mode:** Always-grounded live `web_search` + `web_fetch` pipeline that synthesizes curated Markdown responses with inline clickable citations and source previews. *Think of Perplexity capabilities for free with your own API.*<br>• **Remote Control & Synced Work Sidebar:** Mirrors Desktop's Work sidebar from Google Drive `appDataFolder` sync and connects peer-to-peer to your online Desktop & VS Code instances (`Operon Work` & `VS Code`) over encrypted WebRTC DataChannels (`str0m` + Non-Trickle ICE) to dispatch tasks, monitor progress, and approve actions remotely. |
| **Operon for Desktop** *(Title: `Operon`)* | **Desktop App** (Windows, macOS, Linux) | **Autonomous Agent Workstation + AI Research.**<br>• **AI Research Mode:** Always-grounded live `web_search` + `web_fetch` pipeline with curated Markdown responses, inline clickable citations, and source previews (kept isolated from local OS/shell tools).<br>• **Work Mode (`Operon Work`):** Full autonomous agent runtime (Antigravity/Claude Code/OpenClaw-style) with shell/filesystem execution, persistent Markdown memory (`SOUL.md`, `MEMORY.md`), scheduled heartbeats/cron jobs, and a unified MCP Connectors client supporting any prebuilt external MCP servers and allowlisted inbound connector notifications.<br>• Clean two-mode switcher between `AI Research` and `Work`. |
| **Operon for VS Code** *(Title: `Operon`)* | **VS Code Extension** | **Developer-Focused IDE Agent.**<br>• Powered by the exact same shared Rust agent core as `Operon Work`—synchronized automatically with zero duplicate setup.<br>• Consumer automations and inbound connector listeners stay scoped to Desktop to focus purely on codebase context, inline diffs, and terminal workflows. |
| **Operon for Chrome** *(Title: `Operon`)* | **Chrome / Edge Sidebar Extension** | **Autonomous Browser Co-Pilot.**<br>• Side-panel UI for live page summaries, DOM/accessibility-tree navigation, multi-tab research, and autonomous form-filling (e.g., job applications) using your unified Operon profile. |

## **Core Technical Decisions**

### Zero-Bloat Tech Stack

* **Backend & Agent Core:** **Rust** compiled into shared library crates and a headless daemon binary (~50–60 MB RAM footprint).
* **Desktop & Mobile Shells:** **Tauri v2** uses native OS WebViews (`WKWebView` / Android System WebView / WebView2) to keep mobile binaries tiny while sharing 100% of the Rust backend.
* **Frontend UI:** **Pure Static TypeScript + HTML + CSS zero dev servers** (no Vite, no heavy JS UI frameworks). Compiled directly to static assets.

### Single Shared UI Across All Surfaces

* Every surface (Mobile, Desktop, VS Code, Chrome) loads the exact same static UI bundle.
* **Capability-Driven Host Detection:** At boot, `app.ts` detects the runtime environment (`mobile`, `desktop`, `vscode`, `chrome`), sets `<html data-host="...">` to apply platform-specific CSS (e.g., docked sidebar on Desktop vs. overlay drawer on Mobile/VS Code/Chrome), and toggles host-specific features (e.g., marking Desktop-only Connectors in VS Code/Chrome/Mobile, showing the Remote Cockpit on Mobile).

### Unified JSON-RPC 2.0 Transport (No Local WebSockets)

Everything communicates through **one JSON-RPC 2.0 router** in Rust:
* **`Desktop`, `VS Code`, & `Chrome`:** Each spawns the lightweight Rust daemon binary as a child process and communicates over **`stdin` / `stdout` JSON-RPC 2.0** (standard LSP / Chrome Native Messaging pattern — zero open local ports).
* **Mobile (`Android` & `iOS`):** Because mobile OS sandboxes restrict spawning child binaries, Tauri mobile compiles the Rust core crate directly inside the app binary and passes the exact same JSON-RPC 2.0 strings over **a single Tauri IPC bridge**.
* **Remote Control Only (P2P WebRTC):** **WebRTC DTLS/SCTP DataChannels** (`str0m` + Non-Trickle ICE) are used *strictly* for encrypted peer-to-peer cross-device remote control (allowing **Mobile** to connect to and control **Desktop** and **VS Code** directly with zero relay-server billing or open local ports).

## **Unified Profile, Storage & Zero-User-DB Sync**

Operon stores **zero user profiles, sessions, or BYOK keys on any backend database**:

1. **Direct Google OAuth 2.0 (PKCE) & Ephemeral Firebase Signaling:** Users sign in directly with Google using the non-sensitive `drive.appdata` scope (`https://www.googleapis.com/auth/drive.appdata`). OAuth tokens are stored securely in the OS Keychain / Android Keystore / iOS Keychain, and the same Google ID token silently exchanges via Firebase Auth (`signInWithIdp`) solely to scope **transient RTDB WebRTC presence & Non-Trickle SDP signaling** under `/users/$uid` (RTDB listeners close immediately once the P2P DataChannel opens).
2. **Plain JSON Storage (No SQL):** All configurations, sessions, indexes, and BYOK keys are stored as atomic, human-readable **JSON files** (plus Markdown memory files) inside `~/.operon/` (see [STORAGE-WORKSPACE-AND-MEMORY.md](STORAGE-WORKSPACE-AND-MEMORY.md)):

```text
~/.operon/
   ├── index.json                  # Lightweight global session manifest & sync hashes
   ├── config/
   │   ├── profile.json            # Google account metadata, plain-JSON BYOK keys & autofill data
   │   ├── config.json             # UI fonts, default workspace path & sync flags
   │   ├── permissions.json        # Tool policies & directory allowlists
   │   ├── mcp.json                # Unified MCP connector definitions & optional inbound sender allowlists
   │   └── cron.json               # Scheduled jobs & heartbeats
   ├── memory/                     # Persistent SOUL.md, MEMORY.md & <topic>.md
   ├── workspace/                  # Local-only default workspace for non-project Work sessions
   └── sessions/
       ├── research/<session-id>/  # Grounded AI Research bundles (<id>.json, .media)
       ├── work/<session-id>/      # Work bundles (<id>.json, subagents, .media)
       └── connectors/<connector-id>/<session-id>/
                                   # Allowlisted inbound MCP connector bundles (<id>.json, subagents, .media)
```

3. **Desktop Synchronization:** `Operon Work`, `Operon for VS Code`, and `Operon for Chrome` all read and write to the same local `~/.operon/` directory using atomic file writes and filesystem watchers (`notify`), keeping sibling apps synchronized locally while triggering debounced real-time Google Drive sync.
4. **Cross-Device Sync via User's Google Drive (`appDataFolder`):** `index.json`, `config/`, `memory/`, and `sessions/` (excluding local-only `workspace/`) mirror automatically to the user's hidden **Google Drive `appDataFolder`**. Signing into Google on any new device pulls their plain-JSON BYOK keys, preferences, and session history immediately with **$0 storage or auth server cost** on our end.
