# Contributing to Operon

Welcome! We are thrilled that you want to help make **Operon** a fast, local-first AI web research, autonomous agent workstation, IDE agent, and browser co-pilot.

Whether you are fixing a bug, adding a model provider, implementing a built-in tool, improving cross-device sync, or polishing the Liquid Glass UI, your contributions are appreciated.

## Table of Contents

1. [Code of Conduct](#code-of-conduct)
2. [Codebase Architecture](#codebase-architecture)
3. [Prerequisites & Development Setup](#prerequisites--development-setup)
4. [Development Workflows](#development-workflows)
5. [Coding & Design Standards](#coding--design-standards)
6. [Submitting Your Contribution](#submitting-your-contribution)

## Code of Conduct

By participating in this project, you agree to abide by our [Code of Conduct](./CODE_OF_CONDUCT.md). Please read it to understand the expectations we have for all community members.

## Codebase Architecture

Operon follows a strict linear dependency graph with zero domain logic in the bridge, zero transport awareness in the core engine, and one shared static UI bundle across all four surfaces:

* **`crates/operon-rs/`**: The self-contained core engine. Manages `~/.operon/` storage and atomic I/O, `notify` file watching, Google OAuth 2.0 PKCE + Drive `appDataFolder` sync, 13-provider LLM normalization and token tracking, the 5-step `PermissionEvaluator`, the Work runtime (`fs_tools`, `memory_*`, `run_command`, `session_tools`, `browser_*`, MCP, cron), and grounded AI Research (`web_search`, `web_fetch`, citations).
* **`crates/operon-bridge/`**: Thin async JSON-RPC 2.0 router library (`RpcRouter` + `BridgeState`) and headless `operon` daemon binary (`--stdio`, `--native-messaging`). Also hosts `event_pump`, `browser_bridge`, and P2P `str0m` WebRTC remote control signaling.
* **`apps/ui/`**: Single shared static frontend (pure TypeScript + HTML + CSS—no Vite, React, Vue, or Tailwind). Compiles `src/ts/` → `dist/js/` and copies assets/styles into `dist/`.
* **`apps/tauri/`**: Desktop (Windows, macOS, Linux) and Mobile (Android, iOS) shells powered by **Tauri v2**, consuming `apps/ui/dist/`. Desktop spawns `operon --stdio`; Mobile embeds `operon-bridge` in-process.
* **`apps/vscode/`**: VS Code extension spawning `operon --stdio` and rendering the shared UI bundle inside a Webview.
* **`apps/chrome/`**: Chrome / Edge MV3 side-panel extension communicating via Chrome Native Messaging (`dev.operon.host` / `operon --native-messaging`).
* **`scripts/`**: Cross-surface build, runner, model-catalog sync, and Chrome Native Messaging registration helpers.
* **`docs/`**: Canonical architecture, storage, RPC, tool, permission, and UI specifications.
* **`tests/`**: Workspace-level E2E daemon and script tests (`e2e-rpc.mjs`, `scripts.test.mjs`).

## Prerequisites & Development Setup

### 1. System Requirements

* **Rust & Cargo**: Latest stable toolchain via [rustup](https://rustup.rs/).
* **Node.js & npm**: v24+ (for `apps/ui/`, `apps/vscode/`, `scripts/`, and E2E tests).
* **Tauri CLI v2**: `cargo install tauri-cli --version "^2.0"`.
* **Tauri Prerequisites**:
  * *Windows*: Visual Studio Build Tools (C++ build tools) and WebView2.
  * *macOS / Linux*: Follow the [Tauri Prerequisites Guide](https://v2.tauri.app/start/prerequisites/) (`webkit2gtk`, `libgtk-3`, `patchelf`, etc.).
* **Android Studio / SDK** *(optional)*: Required only when building **Operon Mobile** for Android.

### 2. Cloning & Environment Variables

```bash
git clone https://github.com/lukagray-dev/Operon.git
cd Operon
```

OAuth and Firebase RTDB signaling metadata are supplied via environment variables (or a gitignored `.env` file) and compiled via `option_env!`:

```env
OPERON_GOOGLE_CLIENT_ID=...
OPERON_GOOGLE_CLIENT_SECRET=...
OPERON_FIREBASE_API_KEY=...
OPERON_FIREBASE_DATABASE_URL=...
```

## Development Workflows

### Build & Run Helpers

Run these from the repository root:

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

Before opening a PR, run the relevant checks for the layers you touched:

```bash
# Rust lint & full workspace tests
cargo clippy --offline --workspace --all-targets -- -D warnings
cargo test --offline --workspace --all-targets

# Shared UI (apps/ui)
cd apps/ui && npm run typecheck && npm test && npm run build

# VS Code Extension (apps/vscode)
cd apps/vscode && npm run typecheck && npm test && npm run build

# Full build & E2E RPC/script smoke tests (from repo root)
CARGO_NET_OFFLINE=true node scripts/build/build-all.mjs
node --test tests/e2e-rpc.mjs tests/scripts.test.mjs
```

## Coding & Design Standards

### 1. Zero-Bloat UI & Liquid Glass Design (`apps/ui/`)

* **Pure Static TypeScript + HTML + CSS Only**: Do not introduce Vite, React, Vue, Tailwind, or external CDNs.
* **Bundled Fonts & Assets Only**: Use only bundled assets in `apps/ui/src/assets/` (`--mono-font`, `--assistant-font`, `--ui-font`). Do not reference system fonts (`-apple-system`, `Segoe UI`, `system-ui`, `sans-serif`, `serif`, `monospace`) or external URLs.
* **No Emojis in UI Chrome**: Use crisp SVGs from `apps/ui/src/assets/icons/` for all UI labels, controls, and status pills.
* **Monochrome + Crimson Red**: Follow `--bg-canvas: #000000` and Liquid Glass tokens (`--glass-bg`, `--glass-border`, `--glass-specular-top`). Reserve crimson red (`--danger-*`) strictly for destructive or high-risk actions.
* **Single Shared `RpcClient`**: Feature modules must import `getRpc()` from `../shared/rpc.js` inside their own `ipc.ts`—never call `__TAURI_INTERNALS__`, `acquireVsCodeApi`, or `chrome.runtime` directly.

### 2. Core Engine & Bridge Boundaries

* **Read the Spec First**: Check the relevant spec in `docs/` (`IDEA.md`, `FOLDER-STRUCTURE.md`, `UI-PREFERANCES.md`, `PERMISSION-and-TOOLS.md`, `STORAGE-WORKSPACE-AND-MEMORY.md`, `SYSTEM-PROMPT-AND-SESSIONS.md`, `TOOLS-AND-RESEARCH.md`, `RPC-AND-TRANSPORTS.md`, `UI-ARCHITECTURE-AND-MOCKING.md`) before changing schemas or RPC methods.
* **Zero Domain Logic in `operon-bridge`**: Never perform direct `~/.operon/` filesystem I/O, run `notify` watchers, or call LLM HTTP endpoints in the bridge—delegate to `operon-rs`.
* **Stdout Purity**: All diagnostic logs in the `operon` daemon binary must go strictly to `stderr` so `stdout` carries pure JSON-RPC frames.
* **Direct `serde` Passthrough**: Reuse `operon-rs` structs directly across `operon-bridge` instead of creating duplicate DTOs.

### 3. Tools, Schemas & Security Model

* **Pure Raw-Text Tool Outputs**: Built-in tools return raw text framed by `=== <Summary Header> ===` banners (never serialized JSON) and 3-part errors (`What failed:`, `Context:`, `How to fix:`).
* **Cross-Provider JSON Schemas**: Do not use `oneOf` or `"default"` keys in tool `input_schema`; document defaults in parameter descriptions and enforce all bounds deterministically in Rust.
* **Permissions & Sandboxing**:
  * Path-dependent `fs_tools` must route through `PermissionEvaluator` and respect `allowed_directories` (triggering the 3-choice Out-of-Bounds prompt when outside).
  * `memory_*` tools must enforce canonical containment inside `~/.operon/memory/` and protect `SOUL.md` and `MEMORY.md` from deletion.
  * Inbound MCP connectors must verify sender IDs against `inbound.allowlist` in `config/mcp.json` before creating or resuming a session.
  * AI Research mode (`res_<ULID>`) must stay strictly isolated to `web_search`, `web_fetch`, and `ask_question`.

## Submitting Your Contribution

### 1. Branch Naming

Create a new branch off `dev`:

* Features: `feat/your-feature-name`
* Bug fixes: `fix/bug-description`
* Documentation: `docs/what-changed`

### 2. Commit Guidelines

Use semantic commit messages:

* `feat(ui): add citation pill preview drawer`
* `fix(core): harden SSRF redirect check in web_fetch`
* `docs: update contributing guidelines`
* `refactor(bridge): clean up browser_bridge reverse-RPC timeouts`

### 3. Submitting the PR

1. Push your branch to your fork:

   ```bash
   git push origin feat/your-feature-name
   ```

2. Open a Pull Request pointing **to the `dev` branch**.
3. **Do not merge directly to `main`**: The `main` branch is reserved for releases.

---

Thank you for contributing to Operon! For questions, open a discussion or reach out at `heylukagray@gmail.com`.
