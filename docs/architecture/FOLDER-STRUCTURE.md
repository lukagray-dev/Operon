# Operon Repository Structure

High-level layout of the Operon monorepo. Keep this document focused on folder responsibilities and build/staging flows rather than listing every file.

## Top-Level Layout

```text
Operon/
├── apps/
│   ├── ui/               # Shared zero-bundler TypeScript/HTML/CSS frontend (source of truth)
│   ├── tauri/            # Desktop & Mobile shell (Tauri v2); stages UI into src/
│   ├── vscode/           # VS Code extension host; stages UI into ui/ and daemon into bin/
│   └── chrome/           # Chrome/Edge MV3 extension; stages UI into ui/ and daemon into bin/
├── crates/
│   ├── operon-rs/        # Core Rust engine (config, policy, context, sessions, tools, MCP, sync)
│   └── operon-bridge/    # Async JSON-RPC 2.0 daemon (operon / operon.exe)
├── scripts/
│   ├── build/            # Monorepo build & Tauri pre-build/pre-dev hooks
│   ├── dev/              # One-click launchers (desktop, mobile, chrome)
│   ├── tools/            # Maintenance helpers (Chrome Native Messaging, model catalog sync)
│   └── lib/              # Shared zero-dependency helper modules
├── tests/
│   ├── e2e-rpc.mjs       # Automated E2E JSON-RPC tests
│   ├── scripts.test.mjs  # Automated unit tests for scripts/
│   └── browser/          # Manual/desktop browser & file-picker smoke helpers
└── docs/
    ├── IDEA.md           # High-level project overview
    ├── FOLDER-STRUCTURE.md
    ├── architecture/     # Core engine, RPC, security, storage & prompt design docs
    ├── ui/               # Shared UI component behavior & preferences
    └── milestones/       # Completed milestone logs
```

## Shared UI Staging Flow

`apps/ui/` is built once into `apps/ui/dist/` and copied into each client's gitignored staging folder:

| Client | Staging path | Loaded via |
|---|---|---|
| **Tauri (Desktop & Mobile)** | `apps/tauri/src/` | `frontendDist: "../src"` in `apps/tauri/src-tauri/tauri.conf.json` |
| **VS Code** | `apps/vscode/ui/` (+ `bin/`) | `resolveUiRoot()` in `apps/vscode/src/extension.ts` (falls back to `apps/ui/dist/`) |
| **Chrome / Edge** | `apps/chrome/ui/` (+ `bin/`) | `side_panel.default_path: "ui/index.html"` in `apps/chrome/manifest.json` |

## Common Commands

```bash
# Build & stage all surfaces (UI, daemon, VS Code, Chrome, Tauri)
node scripts/build/build-all.mjs

# Dev launchers
node scripts/dev/run-desktop.mjs
node scripts/dev/run-mobile.mjs
node scripts/dev/run-chrome.mjs

# Tools
node scripts/tools/register-chrome-host.mjs <CHROME_EXTENSION_ID>
node scripts/tools/update-model-catalog.mjs

# Automated tests
node --test tests/e2e-rpc.mjs tests/scripts.test.mjs
```
