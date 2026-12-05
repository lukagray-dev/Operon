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
│   ├── operon-rs/                  # Self-contained core engine (store, sync, LLM clients, Work/Research/Browser, permissions, MCP, cron, channels)
│   └── operon-bridge/              # Unified JSON-RPC 2.0 router lib (`src/lib.rs`) + `operon` daemon (`src/bin/operon.rs`)
│
├── ui/                             # Single shared static frontend (pure TypeScript + HTML + CSS)
│   ├── package.json                # Minimal build/test scripts & TypeScript devDependencies (no Vite/frameworks)
│   ├── tsconfig.json               # Compiles src/ts/ -> dist/js/
│   ├── tsconfig.test.json          # Compiles unit tests -> .test-dist/ (gitignored)
│   ├── scripts/
│   │   └── build-assets.mjs        # Copies src/index.html, src/css/, and src/assets/ -> dist/
│   ├── tests/                      # Unit tests for host detection & RpcClient
│   ├── src/                        # Authored UI source (checked into git)
│   │   ├── index.html              # Single HTML entry point for all 4 surfaces
│   │   ├── assets/                 # UI runtime SVGs, icons, KaTeX, xterm, and bundled fonts
│   │   ├── css/                    # app.css ([data-host] base rules) & shared/tokens.css (fonts, Liquid Glass, palette)
│   │   └── ts/
│   │       ├── app.ts              # Boot coordinator: detectHost -> initRpc -> mount feature modules
│   │       └── shared/             # Core UI infrastructure only (host.ts, rpc.ts, types.ts)
│   └── dist/                       # Compiled & assembled static bundle (gitignored, consumed by all apps)
│       ├── index.html
│       ├── js/                     # Compiled output from src/ts/
│       ├── css/                    # Copied styles from src/css/
│       └── assets/                 # Copied UI assets from src/assets/
│
├── apps/                           # Thin host shells (zero duplicated core logic or UI)
│   ├── tauri/                      # Desktop (Windows/macOS/Linux) + Mobile (Android/iOS) via Tauri v2
│   │   └── src-tauri/              # Tauri crate, tauri.conf.json (frontendDist -> ../../../ui/dist), icons & gen/android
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
│   │   ├── ui/                     # Staged copy of ui/dist/ for .vsix packaging (gitignored)
│   │   └── bin/                    # Staged `operon` binary for .vsix packaging (gitignored)
│   └── chrome/                     # Chrome / Edge MV3 Side Panel Extension
│       ├── manifest.json           # MV3 permissions (sidePanel, nativeMessaging, activeTab)
│       ├── icons/                  # Extension PNG icons (16, 32, 48, 128)
│       ├── native-host/            # Chrome Native Messaging manifest template (dev.operon.host)
│       ├── src/                    # background.js (Side Panel + Native Messaging forwarder)
│       ├── ui/                     # Staged copy of ui/dist/ (gitignored)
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
│   └── TOOLS-AND-RESEARCH.md
├── scripts/                        # Cross-surface build, Desktop/Mobile/Chrome runners & Native Messaging setup
│   ├── build-all.mjs
│   ├── tauri-prepare.mjs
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

* **`operon-rs`:** Self-contained core engine holding shared domain types, error types, atomic JSON/Markdown persistence (`~/.operon/index.json`, `config/*.json`, `memory/`, `sessions/`), `notify` file-watcher helpers, Google OAuth 2.0 PKCE + Drive `appDataFolder` sync, BYOK LLM provider clients, `PermissionEvaluator`, the `Operon Work` runtime (autonomous filesystem/shell tools, `SOUL.md` / `MEMORY.md` memory, MCP server client, scheduled heartbeats/cron, messaging channels), the grounded `AI Research` (`web_search` + `web_fetch`) synthesis pipeline, and browser automation tools.
* **`operon-bridge`:** Exposes the unified JSON-RPC 2.0 router as a library (`src/lib.rs`, compiled directly into `apps/tauri/src-tauri` for Mobile IPC) and provides the lightweight `operon` daemon binary (`src/bin/operon.rs` for `--stdio` and Chrome `--native-messaging`).

### 2. Shared Frontend (`ui/`) vs. Repo Assets (`assets/`)

* **Strict Asset Separation:**
  * Root `assets/` contains repository-level branding and packaging media (`logo.svg`, `logo_background.svg`, `logo.png`).
  * `ui/src/assets/` contains runtime UI graphics (`logo.svg` and UI icons).
* **Feature-Sliced TypeScript Layout:**
  * `ui/src/ts/shared/` holds cross-cutting transport and host infrastructure (`host.ts`, `rpc.ts`, `types.ts`) with a single `RpcClient` initialized once in `app.ts` via `initRpc(host)`.
  * Feature modules (`left-sidebar/`, `main-content/`, `right-sidebar/`, `settings/`, etc.) import `getRpc()` from `../shared/rpc.js` inside their own `ipc.ts` rather than creating per-feature transports.
* **Self-Contained `ui/dist/` Output:**
  * `ui/package.json` compiles `ui/src/ts/` into `ui/dist/js/` and copies `ui/src/index.html`, `ui/src/css/`, and `ui/src/assets/` into `ui/dist/`.

### 3. Host Shells (`apps/`)

* **`apps/tauri/src-tauri/`:** Single Tauri v2 crate for Desktop and Mobile (`#[cfg(mobile)]` calls `operon_bridge::RpcRouter` over Tauri IPC; `#[cfg(not(mobile))]` spawns `operon --stdio` via `DaemonBridge`). Embeds `../../../ui/dist` at build time.
* **`apps/vscode/`:** Node extension host (`extension.ts`) that spawns `operon --stdio`, bridges IDE capabilities, and serves `ui/` (with `../../ui/dist` dev fallback) inside a strict-CSP Webview.
* **`apps/chrome/`:** MV3 side-panel extension that loads `ui/` (staged from `ui/dist/` because Chromium forbids `../` traversal outside the extension root) and connects to `operon --native-messaging` via `dev.operon.host`.

## Build & Run Workflows

1. **Build & stage all surfaces:** `node scripts/build-all.mjs`
2. **Desktop (Tauri):** `scripts\run-desktop.bat` (or `node scripts/run-desktop.mjs`)
3. **Mobile (Android via Tauri):** `scripts\run-mobile.bat` (builds APK first, then installs & launches if a USB-debugging device is connected; pass `--release` for a debug-signed 6.1 MB release APK)
4. **VS Code Extension:** Press `F5` (**Run Operon VS Code Extension** in `.vscode/launch.json`)
5. **Chrome Extension:** `scripts\run-chrome.cmd` (loads `apps/chrome` via Chrome CDP `Extensions.loadUnpacked` and registers `dev.operon.host`)
