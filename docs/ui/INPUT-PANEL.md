# Operon Main Content Input Panel Specification (`docs/ui/INPUT-PANEL.md`)

This document defines the architecture, cross-surface layout rules, pre-first-message Project & Git Branch header behavior, auto-growing textarea mechanics, footer controls (Auto-Approve, Context Window ring, Model & Reasoning selector), Liquid Glass popovers, and JSON-RPC 2.0 contracts for Operon's shared **Main Content Input Panel**.

---

## 1. Cross-Surface Behavior (`desktop`, `mobile`, `vscode`, `chrome`)

All four surfaces render the exact same [index.html](../../apps/ui/src/index.html) and [input.ts](../../apps/ui/src/ts/main-content/input/input.ts) inside `#content-pane` below `#main-content-topbar`:

| Concern | `work` (Project Workspace) | `work` (Standalone / Connector) | `research` (AI Research) |
| :--- | :--- | :--- | :--- |
| **Project & Git Branch Wrapper (`#input-context-bar`)** | **Visible** before 1st user message (`message_count === 0`); **hides** permanently once conversation starts | Hidden | **Never shown** on any surface |
| **Vertical Position (`#main-workspace-stage`)** | Always docked at the bottom below `#main-messages-area` | Identical | Identical |
| **Footer Controls (`#input-footer`)** | `Operon uses AI models and can make mistakes.` (left) + `[auto-approve] [context ring] [provider icon] Model [Level] ⌄` (right) | Identical | Identical |
| **Mobile Behavior (`data-host="mobile"`)** | Identical to Desktop once Work workspace is open after remote connection; `16px` textarea font prevents mobile WebView zoom | Identical | Identical |

---

## 2. File & Module Layout

| Layer | File | Responsibility |
| :--- | :--- | :--- |
| **HTML** | [apps/ui/src/index.html](../../apps/ui/src/index.html) | `#main-workspace-stage`, `#main-messages-area`, `#main-input-region`, `#input-shell`, `#input-context-bar`, `#input-pill`, `#input-footer` |
| **CSS** | [apps/ui/src/css/main-content/input/input.css](../../apps/ui/src/css/main-content/input/input.css) | Bottom-docked stage layout, Project/Branch outer shell, Liquid Glass pill, SVG context ring, popovers, responsive `[data-host]` rules |
| **View-Model Types** | [apps/ui/src/ts/main-content/input/types.ts](../../apps/ui/src/ts/main-content/input/types.ts) | `InputDisplayModel`, `InputAttachmentDraft`, `ContextUsageMetrics`, `InputPopoverKind` |
| **Pure State & Math** | [apps/ui/src/ts/main-content/input/state.ts](../../apps/ui/src/ts/main-content/input/state.ts) | `shouldShowProjectBranchBar`, `buildInputDisplayModel`, `computeContextUsageMetrics`, `computeTextareaAutoHeight`, `computeInputPopoverCoordinates` |
| **Popover Menus** | [apps/ui/src/ts/main-content/input/menu.ts](../../apps/ui/src/ts/main-content/input/menu.ts) | Strict-CSP Liquid Glass popovers for Project, Git Branch, Attach (`+`), and Model + Reasoning Effort |
| **RPC Adapter** | [apps/ui/src/ts/main-content/input/ipc.ts](../../apps/ui/src/ts/main-content/input/ipc.ts) | Typed wrappers over `getRpc()` (`session.*`, `provider.list`, `workspace.branches`, `workspace.checkout`) |
| **Controller** | [apps/ui/src/ts/main-content/input/input.ts](../../apps/ui/src/ts/main-content/input/input.ts) | Bottom-docked input controller, auto-growing textarea, attachment chips, voice toggle, send/stop lifecycle, `session.event` & `storage.changed` listeners |
| **Assets** | `apps/ui/src/assets/icons/main-content/input/` | `folder.svg`, `git-branch.svg`, `attach.svg`, `voice.svg`, `send.svg`, `stop.svg`, `chevron-down.svg`, `auto-approve-enabled.svg`, `auto-approve-disabled.svg`, `reasoning.svg`, `context.svg`, `image.svg`, `file-text.svg`, `at-sign.svg`, `x.svg` plus `animations/listening.svg` and `settings/provider-*.svg` |

---

## 3. Component Anatomy & Interaction Rules

### 3.1 Project & Git Branch Header Wrapper (`#input-context-bar`)

* Controlled deterministically by `shouldShowProjectBranchBar(snapshot, activeSession, draftHasUserMessage)`:
  * Returns `true` **only** when `activeMode === "work"`, `connector_id === null`, `message_count === 0` (and no draft user message submitted yet), and a non-empty `workspace_dir` is resolved.
  * When active, `.input-shell.has-context-bar` wraps `.input-pill` in an elevated translucent outer shell (`border-radius: 24px`, `padding: 4px`) hosting:
    * **Project Switcher (`#btn-input-project`):** `[folder.svg] <Folder Name> ⌄` — opens a popover listing known Work project folders plus `Open Project Folder...` (`showPromptDialog`).
    * **Git Branch Switcher (`#btn-input-branch`):** `[git-branch.svg] <Branch> ⌄` — lists branches via `workspace.branches` and switches via `workspace.checkout`.
  * As soon as the first user message is submitted (or when opening a session with `message_count > 0`), `.has-context-bar` clears and the outer shell collapses cleanly to the single rounded pill.

### 3.2 Prompt Pill (`#input-pill`) & 6.5-Line Auto-Grow Textarea

* **Attach (`#btn-input-attach`, `+`):** Opens a Liquid Glass popover with `Upload Image or File` (hidden `<input type="file" multiple>` + clipboard paste support), `Mention File (@)`, and `Slash Command (/)`. Queued files render as removable attachment chips inside `#input-attachments`.
* **Auto-Growing Textarea (`#prompt-textarea`):**
  * Starts at 1 line (`22px` desktop / `23px` mobile) and grows automatically as text wraps or newlines are added up to **`6.5` visible lines** (`computeTextareaAutoHeight`, ~6–7 lines).
  * Once `scrollHeight` exceeds the `6.5`-line cap, height locks cleanly and `overflow-y` switches to `auto` for smooth internal scrolling.
  * `Enter` submits on Desktop/VS Code/Chrome (`Shift+Enter` inserts newline); on Mobile, `Enter` inserts newline and tapping the Send button submits.
* **Voice (`#btn-input-voice`):** Toggles listening visual feedback (`voice.svg` ↔ `animations/listening.svg`).
* **Send / Stop (`#btn-input-send`):**
  * Disabled until text or attachments are present.
  * When idle and ready, renders high-contrast monochrome CTA (`--accent-mono-bg` / `--accent-mono-fg` with `send.svg`).
  * When `activeStreamingSessionId === activeSessionId`, switches to semantic danger styling with `stop.svg` and invokes `session.cancel` on click.
  * If no session is active (`activeSessionId === null`), sending creates one lazily via `session.create` before calling `session.send`.

### 3.3 Footer Controls (`#input-footer`)

Split across the bottom row directly beneath `#input-shell` (wrapping the disclaimer cleanly below on narrow `mobile` / `chrome` side-panel widths):

1. **Disclaimer (`#input-disclaimer`):** Displays `Operon uses AI models and can make mistakes.` aligned on the left.
2. **Auto-Approve Toggle (`#btn-input-auto-approve`):** `26px × 24px` button (`16px` icon) toggling `appState.autoApprove` (`auto-approve-disabled.svg` ↔ `auto-approve-enabled.svg`) with dynamic hover tooltip (`Auto-approve: Off` / `On`). Hidden in AI Research mode (`showAutoApproveButton: activeMode !== "research"`).
3. **Context Window Indicator (`#input-context-indicator`):**
   * `26px × 24px` container hosting an inline `18px × 18px` (`24×24` viewBox) SVG progress ring (`r = 9`, circumference `56.549`) rotated `-90deg` so it fills clockwise proportionally to `usedTokens / limitTokens` (`computeContextUsageMetrics`).
   * Highlights warning state at `>= 80%` and semantic danger (`--danger-base`) at the configured compaction threshold (`compaction_threshold_ratio`, default `95%`, matching [SYSTEM-PROMPT-AND-SESSIONS.md](../SYSTEM-PROMPT-AND-SESSIONS.md)).
   * Hovering displays exact usage in Operon's Liquid Glass tooltip (`Context window: <used> / <limit> tokens (<percent>%) · Auto-compacts at <threshold>%`).
4. **Model & Reasoning Selector (`#btn-input-model`):**
   * `24px`-tall compact pill displaying `[provider icon] <Model Name> [<Reasoning Level>] ⌄` (`16px` provider icon, `13px` label, using `background-image` for full-color brand SVGs such as `provider-google.svg`, and `mask-image` for `currentColor` SVGs such as `provider-openrouter.svg`, `provider-groq.svg`, `provider-custom.svg`). When reasoning effort is `"off"`, the reasoning text is omitted (`showReasoningLabel: false`).
   * Opens a Liquid Glass popover with a 4-option segmented Reasoning Effort selector (`Off`, `Low`, `Medium`, `High`) and grouped providers/models populated from `provider.list`.

### 3.4 Slash Commands & `@` Mentions

* **Built-in Slash Commands (`/`):** `Side Question` (`/side-question`), `Compact` (`/compact [focus prompt]`, triggers `session.compact`), `Grill` (`/grill`, appends turn-scoped `ask_question` interview instructions), `Plan` (`/plan`, Work only), and `Cron` (`/cron`).
* **Work Sessions (MCP):** Typing `/` opens the existing slash-command drop-up. On an MCP-capable Work runner with tools enabled, the drop-up lists installed, enabled MCP servers alongside built-in commands. Each MCP entry shows its configured server ID and short server-provided description when available. Typing filters the entries by server ID.
* **Server Selection:** Selecting an MCP entry marks that server for the draft prompt. On send, the input panel passes the selected server ID with `session.send`, including when the first prompt creates a session lazily. The Work runner loads the server's eligible tools before the first model request using the same path as [`load_mcp_tools`](../TOOLS-AND-RESEARCH.md#39-on-demand-mcp-session-tools-session_toolsmcp). Later prompts in the same session can use that server without another slash command.
* **Availability:** AI Research and Work sessions with tools disabled omit MCP entries. Remote Work uses the catalog and permissions of the host executing the turn. If the selected server becomes unavailable before send, the input panel reports the error and retains the prompt and attachments for retry.
* **`@` Mentions:** Supports `Files`, `Directories` (Work mode with workspace), `Rules`, and `Terminal` (`desktop` and `vscode` only). Submitting a prompt containing `@terminal` attaches the last ≤200 lines / 16,000 characters as a `<terminal_output>` block (read from `xterm.buffer.active` on Desktop, or from VS Code's shell-integration rolling buffer via host-local `terminal.read_recent`).

---

## 4. JSON-RPC 2.0 & Mock Transport Coverage

All communication routes strictly through `getRpc()` ([apps/ui/src/ts/shared/rpc.ts](../../apps/ui/src/ts/shared/rpc.ts)) and is backed in `?mock=1` previews by [apps/ui/src/ts/shared/mockTransport.ts](../../apps/ui/src/ts/shared/mockTransport.ts):

* `provider.list` — Returns configured providers, model catalog metadata (`context_window`, `supports_vision`, `supports_reasoning`), and mode defaults.
* `mcp.list` — Returns the host's MCP server IDs and descriptions for the slash-command drop-up. The mock transport returns its configured MCP server IDs, so the same composer can pass the selected `mcp_server_id` through `session.send` in previews.
* `workspace.branches` / `workspace.checkout` — Discovers and switches the active Git branch for a project `workspace_dir`.
* `session.create` / `session.get` / `session.send` / `session.compact` / `session.cancel` — Manages conversation creation, prompt submission with attachments, explicit manual compaction with optional focus instructions, simulated `session.event` streaming (`WorkSpanTick` → `TextDelta` → `WorkSpanClosed` → `TokenUsageUpdated` → `TurnComplete` → `Done`), and mid-turn cancellation.

---

## 5. Verification Commands

* **UI Typecheck, Unit Tests & Bundle:**
  * `npm run typecheck` (in `apps/ui/`)
  * `npm test` (in `apps/ui/`, including [input.test.ts](../../apps/ui/tests/input.test.ts))
  * `npm run build` (in `apps/ui/`)
* **Cross-Surface Staging:**
  * `node scripts/build-all.mjs` (from repo root)
