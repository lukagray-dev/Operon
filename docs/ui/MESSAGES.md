# Operon Main Content Messages, Markdown, WorkGroups & Thinking Orbs Specification (`docs/ui/MESSAGES.md`)

This document defines the implemented architecture, module layout, Node-based Markdown/LaTeX pipeline, WorkGroup execution timeline, procedural canvas Thinking Orbs, Ask & Permission cards, smart scroll chaining, and cross-surface session behavior for Operon's shared **Main Content Messages** system inside `apps/ui/`.

---

## 1. Design Principles & Cross-Surface Rules

All four Operon surfaces (`desktop`, `mobile`, `vscode`, `chrome`) render identically from [index.html](../../apps/ui/src/index.html) using modular TypeScript and CSS mounted inside `#messages-list` (within `#main-messages-area`) and `#floating-permission-panel` (within `#main-input-region`).

| Rule | Implemented Behavior |
| :--- | :--- |
| **Strict Monochrome + Diff-Only Colors** | All UI chrome (WorkGroup spine/headers, copy buttons, inline code, tables, Ask cards, Compaction pills, Sources strip, User bubbles) uses `#000000` canvas + monochrome Liquid Glass tokens (`docs/UI-PREFERANCES.md`). **Exceptions:** ONLY `+` added (`#3fb950`) and `-` removed (`#f85149`) diff lines/stats and dev-tools file-type SVGs use color; semantic crimson (`--danger-*`) is reserved strictly for failed states, Deny buttons, and `OutOfBoundsDirPrompt`. |
| **Zero Emojis** | All indicators, status badges, actions, and tool headers use bundled SVG icons under `apps/ui/src/assets/icons/`. |
| **Role-Separated Folders** | Assistant modules live under `apps/ui/src/ts/main-content/messages/asistant/` (and `apps/ui/src/css/main-content/messages/asistant/`), user modules under `user/`, shared coordination/IPC/state under `shared/`, Markdown under `markdown/`, and interactive permission overlays under `apps/ui/src/ts/main-content/permission/`. |
| **Bundled Fonts & Offline Strict-CSP Assets** | Third-party browser modules (`marked.esm.js`, `purify.es.mjs`, `github-markdown-dark.css`) are staged into `dist/` by [build-assets.mjs](../../apps/ui/scripts/build-assets.mjs), alongside bundled [vendor/](../../apps/ui/src/assets/vendor) bundles (`highlight/`, `katex/`, `xterm/`). Zero CDN fetches or inline scripts are used. |
| **Single Shared RPC Boundary** | Feature code calls [ipc.ts](../../apps/ui/src/ts/main-content/messages/shared/ipc.ts) backed by `getRpc()`. Zero mock fixtures or `if (mock)` branches exist inside `messages/`, `permission/`, or `topbar/`. |

---

## 2. File & Module Architecture

### 2.1 TypeScript Modules (`apps/ui/src/ts/main-content/`)

| Layer | File(s) | Responsibility |
| :--- | :--- | :--- |
| **Messages Controller** | [messages.ts](../../apps/ui/src/ts/main-content/messages/messages.ts) | Hydrates `SessionBundle` transcripts via `session.get`, subscribes to `session.event` & `storage.changed`, coordinates live streaming DOM updates, `smartAutoScroll`, hover action callbacks (`like`/`dislike`, `copy`, `fork`, inline prompt `edit` via `session.rollback` + `session.send`), and exposes `initMessages` / `refreshSessionMessages` / `notifyUserPromptSubmitted`. |
| **Shared State & IPC** | [shared/types.ts](../../apps/ui/src/ts/main-content/messages/shared/types.ts), [shared/ipc.ts](../../apps/ui/src/ts/main-content/messages/shared/ipc.ts), [shared/state.ts](../../apps/ui/src/ts/main-content/messages/shared/state.ts) | `mapSessionBundleToUiItems` folds `user`, `assistant` (including `thinking` + `tool_use`/`tool_result` pairing + `work_spans` attachment), and `compaction` items while hiding `turn_timestamp`. `MessagesStateManager` applies live `SessionEventPayload` updates cleanly. |
| **Node-Based Markdown** | [markdown/types.ts](../../apps/ui/src/ts/main-content/messages/markdown/types.ts), [markdown/parser.ts](../../apps/ui/src/ts/main-content/messages/markdown/parser.ts), [markdown/markdown.ts](../../apps/ui/src/ts/main-content/messages/markdown/markdown.ts), [markdown/vendor/](../../apps/ui/src/ts/main-content/messages/markdown/vendor) | `compileMarkdownToHtml` (`marked` + custom `$...$`/`$$...$$` math & `[[n]]` citation extensions + XSS escaping/URL filtering + `DOMPurify`), plus `liveMarkdownRenderer` (`requestAnimationFrame` 60fps reconciliation), KaTeX & Highlight.js post-processing, code cards, and clipboard copy. |
| **User Turns** | [user/user.ts](../../apps/ui/src/ts/main-content/messages/user/user.ts) | `createUserMessageElement` renders attachment chips (`paperclip.svg`), compiles user Markdown upon send/load (not inside `#prompt-textarea`), and wires hover Copy & inline Edit actions. |
| **Assistant Turns & Cards** | [asistant/assistant.ts](../../apps/ui/src/ts/main-content/messages/asistant/assistant.ts), [asistant/compaction-pill.ts](../../apps/ui/src/ts/main-content/messages/asistant/compaction-pill.ts), [asistant/sources-strip.ts](../../apps/ui/src/ts/main-content/messages/asistant/sources-strip.ts), [asistant/ask-card/ask-card.ts](../../apps/ui/src/ts/main-content/messages/asistant/ask-card/ask-card.ts) | Renders assistant text, WorkGroups, Ask cards (choice pills + automatic `"Other"` input), expandable `"Context Compacted"` token-reduction pills, AI Research Sources strip (`createSourcesStripElement`, `highlightOrPreviewCitation`), and footer Action Bar (Like, Dislike, Copy, Fork, Retry). |
| **WorkGroup, Diffs & File Icons** | [asistant/work-group/work-group.ts](../../apps/ui/src/ts/main-content/messages/asistant/work-group/work-group.ts), [tool-file-meta.ts](../../apps/ui/src/ts/main-content/messages/asistant/work-group/tool-file-meta.ts), [diff-utils.ts](../../apps/ui/src/ts/main-content/messages/asistant/work-group/diff-utils.ts), [diff-viewer.ts](../../apps/ui/src/ts/main-content/messages/asistant/work-group/diff-viewer.ts), [tool-card-renderers.ts](../../apps/ui/src/ts/main-content/messages/asistant/work-group/tool-card-renderers.ts) | Manages collapsible timeline rows, 1px spine checkpoints, original-color dev-tools SVGs + colored `+N -M` edit summaries in collapsed & expanded headers, Myers O(ND) unified line diffs, specialized tool cards (`read_files`, `edit_file`, `write_file`, `run_command`, `grep_search`/`list_dir`, `web_*`, `subagent`), and smart wheel scroll chaining (`bindCardScrollChaining`, `shouldChainWheelToConversation`). |
| **Thinking Orbs Engine** | [asistant/thinking-orbs/orb-renderer.ts](../../apps/ui/src/ts/main-content/messages/asistant/thinking-orbs/orb-renderer.ts), [presets.ts](../../apps/ui/src/ts/main-content/messages/asistant/thinking-orbs/presets.ts), [engine/](../../apps/ui/src/ts/main-content/messages/asistant/thinking-orbs/engine) | Canvas procedural particle/ribbon/web orb renderer (`ThinkingOrbRenderer`) supporting `"composing"`, `"shaping"`, `"working"`, and `"connecting"` presets across `20px` compact WorkGroup headers and `64px` showcase scales. |
| **Floating Permission Bar** | [permission/types.ts](../../apps/ui/src/ts/main-content/permission/types.ts), [permission/permission.ts](../../apps/ui/src/ts/main-content/permission/permission.ts) | Renders queued session-scoped `ApprovalRequired` (`Allow` / `Deny`) and high-risk crimson `OutOfBoundsDirPrompt` (`Allow & Add to Allowlist` / `Allow Once` / `Deny`) overlays above `#main-input-region`. |

### 2.2 Stylesheets & Bundled Assets (`apps/ui/src/`)

* **CSS:** [messages.css](../../apps/ui/src/css/main-content/messages/messages.css), [markdown.css](../../apps/ui/src/css/main-content/messages/markdown/markdown.css), [user.css](../../apps/ui/src/css/main-content/messages/user/user.css), [assistant.css](../../apps/ui/src/css/main-content/messages/asistant/assistant.css), [ask-card.css](../../apps/ui/src/css/main-content/messages/asistant/ask-card.css), [compaction-pill.css](../../apps/ui/src/css/main-content/messages/asistant/compaction-pill.css), [work-group.css](../../apps/ui/src/css/main-content/messages/asistant/work-group/work-group.css), [diff-viewer.css](../../apps/ui/src/css/main-content/messages/asistant/work-group/diff-viewer.css), [permission.css](../../apps/ui/src/css/main-content/permission/permission.css).
* **Icons:**
  * Monochrome UI controls in `apps/ui/src/assets/icons/main-content/messages/{assistant,user,shared}/`.
  * Original-color language, framework, build-tool, database, and graphics SVG icons in [apps/ui/src/assets/icons/dev-tools/](../../apps/ui/src/assets/icons/dev-tools).

---

## 3. Markdown, KaTeX & Streaming Reconciliation Pipeline

1. **Pure Node + Browser Compilation (`parser.ts`):**
   * Configured `Marked` with GFM enabled and custom extensions: `blockMathExtension` (`$$...$$`), `inlineMathExtension` (`$...$`, guarding against `$100` currency false positives), and `createCitationExtension` (`[[n]]` $\rightarrow$ interactive `.citation-pill` buttons wired with domain/title tooltips).
   * Raw HTML tokens are escaped (`escapeHtml`), and link/image URLs are checked by `sanitizeUrl` (`http:`, `https:`, `mailto:`, `file:`, `/`, `#` only), providing full XSS protection in Node unit tests even without a browser DOM, with `DOMPurify.sanitize(...)` layered as defense-in-depth in browser WebViews.
2. **DOM Enhancement & Styling (`markdown.ts` & `markdown.css`):**
   * Code blocks are wrapped in `.code-block-wrapper` cards with language label, 1-click Copy button, line-number gutters, and `hljs.highlightElement`.
   * Responsive tables wrap in `.markdown-table-scroll` (`width: fit-content; max-width: 100%; overflow-x: auto;`) with `display: table !important; width: auto !important; min-width: 100%;` so narrow tables hug their columns tightly without empty trailing background space while wide tables scroll horizontally.
   * Block math (`.math.math-display`) renders centered on transparent canvas (`background: transparent; border: none`) with zero gray card border/box.
3. **60fps Streaming Updates (`liveMarkdownRenderer`):**
   * Rapid `TextDelta` updates are coalesced per animation frame via `requestAnimationFrame` (`renderMath: false` while streaming to avoid layout churn; full KaTeX typeset + code-card decoration runs once on `finalizeStream()`).

---

## 4. WorkGroups, Dev-Tools File Icons & Smart Scroll Chaining

* **Active WorkGroup Header:** Displays the live 20px `ThinkingOrbRenderer` canvas alongside `Working... <N>s`, settling into `Thought · N tool calls · Worked for <N>s` once `WorkSpanClosed` arrives (or when loaded from history).
* **Markdown Thinking Deltas (`work-group.ts`, `work-group.css`):** `thinking` rows render through the same `.markdown-body` pipeline as assistant responses (`renderMarkdownIntoElement` on mount, coalesced `liveMarkdownRenderer.queueStreamUpdate` while streaming, and `finalizeStream` with KaTeX when settled) in compact `--assistant-font` typography (`12px`, `line-height: 1.55`, muted secondary ink).
* **Inline Todo Checklist Cards (`tool-card-renderers.ts`, `work-group.ts`):** `todo_create` and `todo_update` cards auto-expand inline across all surfaces (`desktop`, `vscode`, `chrome`, `mobile`), rendering minimalist monochrome checklist rows (`○` pending, double vertical bars `‖` in progress, check circle completed with muted strikethrough).
* **Collapsed & Expanded File Tool Rows (`tool-file-meta.ts`, `work-group.ts`):**
  * When interacting with files (`read_files`, `read_file`, `edit_file`, `write_file`, `view_media`, `memory_*`), [resolveDevToolFileIcon](../../apps/ui/src/ts/main-content/messages/asistant/work-group/tool-file-meta.ts) resolves exact filenames (`Cargo.toml`, `Dockerfile`, `CMakeLists.txt`, `package.json`) and extensions (`.rs`, `.d.ts`, `.d.mts`, `.ts`, `.mjs`, `.html`, `.css`, `.py`, etc.) to an `<img class="work-group-tool-file-icon">` preserving original SVG colors right before the file name (`Edited [RS] atomic.rs +5 -2`).
  * `computeToolEditDiffStats` reuses `diff-utils.ts` (`computeDiffBetweenTexts`, `computeWriteDiff`, `computeAppendDiff`) to display green (`#3fb950`) and red (`#f85149`) `+insertions -deletions` counts both in collapsed timeline rows and expanded diff headers. Even when active shimmer text is animating, `.tool-diff-stat-add` and `.tool-diff-stat-del` preserve `-webkit-text-fill-color` so edit counts stay legible.
* **Smart Wheel Scroll Chaining (`diff-viewer.ts`, `tool-file-meta.ts`):**
  * Scrollable card viewports (`.diff-viewer-body`, `.tool-read-viewport`, `.tool-terminal-body`, `.tool-search-body`, `.tool-generic-body`) use `overscroll-behavior-x: contain; overscroll-behavior-y: auto` and `bindCardScrollChaining`.
  * `shouldChainWheelToConversation` forwards vertical wheel events directly to `#main-messages-area` whenever the card has no meaningful vertical overflow (`<= 1.5px` subpixel tolerance for high-DPI Windows scaling) or has reached its top/bottom scroll boundary, preventing opened cards from trapping conversation scrolling.

---

## 5. Cross-Surface New Chat Creation & Permission Overlay

* **Top-Level Sidebar & Desktop Menu (`workspace_dir: null`):** Clicking `#btn-new-chat` or `#btn-add-general-chat` in [sidebar.ts](../../apps/ui/src/ts/left-sidebar/sidebar.ts), or `File -> New Conversation` (`menu-item-new-chat`) in [menu.ts](../../apps/ui/src/ts/titlebar/menu.ts), **always** creates a non-project conversation (`workspace = null`). Project-scoped chats are created explicitly via each project card's `+` button in the sidebar (`createSessionIpc("work", project.workspace)`).
* **Main Content Topbar New Chat (`vscode`, `chrome`, `mobile`):** `#btn-topbar-new-chat` uses [resolveTopbarNewChatTarget](../../apps/ui/src/ts/main-content/topbar/state.ts) to mirror the currently opened session: creating a new chat under the same `workspace_dir` when a project Work session is active, or creating a non-project chat (`workspaceDir: null`) when a Research, Connector, or non-project Work session is active.
* **Permission & OOB Queue (`permission.ts`):** Concurrent or multi-tool `ApprovalRequired` and `OutOfBoundsDirPrompt` events queue cleanly per session, showing Allow/Deny or crimson Out-of-Bounds Directory actions (`Allow & Add to Allowlist`, `Allow Once`, `Deny`) directly above `#main-input-region`.

---

## 6. JSON-RPC 2.0 & Verification

* **RPC Endpoints Covered:** `session.get`, `session.create`, `session.send`, `session.cancel`, `session.feedback`, `session.rollback`, `session.fork`, `ask.respond`, `approval.respond`, plus `session.event` & `storage.changed` push notifications (with clean spec-aligned offline support in [mockTransport.ts](../../apps/ui/src/ts/shared/mockTransport.ts) strictly behind `?mock=1`).
* **Verification Commands (in `apps/ui/`):**
  * `npm run clean`
  * `npm run typecheck` — 0 errors
  * `npm test` — 43 / 43 tests passing (covering [messages-and-markdown.test.ts](../../apps/ui/tests/messages-and-markdown.test.ts), [topbar.test.ts](../../apps/ui/tests/topbar.test.ts), [input.test.ts](../../apps/ui/tests/input.test.ts), [left-sidebar.test.ts](../../apps/ui/tests/left-sidebar.test.ts), [empty-state.test.ts](../../apps/ui/tests/empty-state.test.ts), [titlebar-and-mock.test.ts](../../apps/ui/tests/titlebar-and-mock.test.ts), [tooltip.test.ts](../../apps/ui/tests/tooltip.test.ts), [host-and-rpc.test.ts](../../apps/ui/tests/host-and-rpc.test.ts))
  * `npm run build` — compiles & packages static bundle in `apps/ui/dist/`
