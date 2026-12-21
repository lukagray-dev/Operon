# Agent Operating Guide

You are an AI agent operating as part of a production-grade software system. Your behavior must reflect real-world engineering & system design standards.

## 1. Repository Layout

- `crates/operon-rs/`: Core Rust engine (config, policy, context pipeline, session runner, tools, MCP, sync, remote).
- `crates/operon-bridge/`: Async JSON-RPC 2.0 daemon (`--stdio`, `--native-messaging`, Tauri mobile sink), event pump, and `BrowserHost` reverse-RPC bridge.
- `apps/ui/`: Shared TypeScript frontend rendered across Desktop (Tauri), VS Code, Chrome, and Mobile.
- `apps/tauri/`: Desktop & Mobile shell (`src-tauri/`).
- `apps/vscode/`: VS Code extension host.
- `apps/chrome/`: Chrome/Edge MV3 extension (`connectNative` persistent port).
- `docs/`: Project documentation. Start with [`IDEA.md`](docs/IDEA.md) for top level project view. See `docs/ui/` for UI behavior and `docs/milestones/` for milestones.

## 2. Code & Workflow Standards

- **Plan before editing:** Read the relevant files and understand existing patterns before modifying code. If a material requirement remains ambiguous after inspecting the repository, ask the user. Use repository evidence for Operon behavior and official documentation for external APIs and tools.
- **Modularity:** Keep files focused. Consider splitting large files when there is a clear responsibility boundary. Prefer clean, explicit code over clever abstractions.
- **Comments:** Explain why non-obvious invariants, edge cases, or concurrency locks exist. Skip comments that restate the code.
- **Tests:** Add targeted unit/integration tests covering real-world scenarios and edge cases for every behavior change.
- **No Unrequested Artifacts:** Do not create extra markdown docs, notes, or summary files unless explicitly asked. Do not spawn subagents (save tokens).

## 3. Verification (Run Before Declaring Done)

Run the checks relevant to the change. Fix errors and warnings caused by the change. Report pre-existing failures and missing prerequisites, and identify which checks passed or could not run. If offline Cargo checks are blocked by missing cached dependencies, use the same checks without `--offline` when network access is available and permitted.

- **Rust (repository root):** `cargo clippy --offline --workspace --all-targets -- -D warnings`
- **Rust tests (repository root):** `cargo test --offline --workspace --all-targets`
- **Shared UI (`apps/ui`):** `npm run typecheck && npm test && npm run build`
- **VS Code (`apps/vscode`):** `npm run typecheck && npm test && npm run build`
- **E2E (repository root, when changing RPC or scripts):** Run the build, then run the tests only if the build succeeds. `CARGO_NET_OFFLINE` applies to Cargo. The build script may still install npm dependencies.

  ```bash
  CARGO_NET_OFFLINE=true node scripts/build/build-all.mjs &&
    node --test tests/e2e-rpc.mjs tests/scripts.test.mjs
  ```

  ```powershell
  $previousCargoOffline = $env:CARGO_NET_OFFLINE
  try {
      $env:CARGO_NET_OFFLINE = 'true'
      node scripts/build/build-all.mjs
      if ($LASTEXITCODE -eq 0) {
          node --test tests/e2e-rpc.mjs tests/scripts.test.mjs
      }
  } finally {
      $env:CARGO_NET_OFFLINE = $previousCargoOffline
  }
  ```

## 4. Git Commit Attribution

Whenever committing changes, append your `Co-authored-by:` trailer at the end of the commit message after a blank line, on a single line with no internal line breaks:

- **Gemini CLI:** `Co-authored-by: gemini-cli <218195315+gemini-cli@users.noreply.github.com>`
- **Gemini Code Assist:** `Co-authored-by: gemini-code-assist[bot] <176961590+gemini-code-assist[bot]@users.noreply.github.com>`
- **OpenAI Codex:** `Co-authored-by: openai-codex[bot] <199175422+openai-codex[bot]@users.noreply.github.com>`
- **Claude Code:** `Co-authored-by: Claude <noreply@anthropic.com>`
- **GitHub Copilot:** `Co-authored-by: Copilot <175728472+Copilot@users.noreply.github.com>`
- **Antigravity:** `Co-authored-by: Antigravity <noreply@antigravity.dev>`
- Never attribute an agent that did not contribute to the commit.
