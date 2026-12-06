# Operon UI Architecture, Anti-Hallucination Rules & Transport Mocking

This document is the canonical engineering guide for building **`apps/ui/`** (and wiring it to `operon-bridge` / `operon-rs`). It exists so **every future implementation session** builds production-grade UI code directly against Operon's frozen specifications without inventing APIs, duplicating DTOs, or scattering throwaway dummy code across feature modules.

---

## 1. Mandatory Pre-Read Contract (Zero Spec Guesswork)

Before writing or editing any file inside `apps/ui/`, read and ground every type, method, layout rule, and asset in these exact documents—**never invent field names, RPC methods, or styles from memory**:

| Concern | Canonical Source of Truth |
| :--- | :--- |
| Surface capabilities (`mobile`, `desktop`, `vscode`, `chrome`) | [docs/IDEA.md](IDEA.md) |
| Folder layout, zero-framework rules & `apps/ui/dist/` build | [docs/FOLDER-STRUCTURE.md](FOLDER-STRUCTURE.md) |
| Colors, Liquid Glass CSS tokens, bundled fonts (`KodeMono`, `Literata`, `OpenSans`) | [docs/UI-PREFERANCES.md](UI-PREFERANCES.md) |
| `~/.operon/` configs (`index.json`, `profile.json`, `config.json`, `channels.json`, `mcp.json`, `cron.json`) | [docs/STORAGE-WORKSPACE-AND-MEMORY.md](STORAGE-WORKSPACE-AND-MEMORY.md) |
| `permissions.json`, 3-state controls, OOB directory prompt, high-risk warnings | [docs/PERMISSION-and-TOOLS.md](PERMISSION-and-TOOLS.md) |
| `ContentBlock`, `work_spans`, `sources`, `[[n]]` citations, `todos`, `sub_<ULID>.json`, compaction, rollback, `fork`, `like`/`dislike` | [docs/SYSTEM-PROMPT-AND-SESSIONS.md](SYSTEM-PROMPT-AND-SESSIONS.md) |
| Built-in tool outputs, `ask_question` (`"Other"` auto-field), `browser_*` tools | [docs/TOOLS-AND-RESEARCH.md](TOOLS-AND-RESEARCH.md) |
| Exact JSON-RPC 2.0 methods, notifications (`session.event`, `storage.changed`), error codes | [docs/RPC-AND-TRANSPORTS.md](RPC-AND-TRANSPORTS.md) |

### Non-Negotiable UI Guardrails

1. **Pure Static TypeScript + HTML + CSS Only:** Zero Vite, React, Vue, Tailwind, or external CDNs (`apps/ui/package.json` uses only `typescript` + `node`).
2. **Bundled Assets & Fonts Only:** Use only fonts in `apps/ui/src/assets/fonts/` (`KodeMono`, `JetBrains Mono`, `Fira Code`, `Literata`, `Lora`, `Merriweather`, `OpenSans`, `Roboto`, `Inter`), KaTeX, Highlight.js, xterm, and SVGs/icons in `apps/ui/src/assets/`. **Never** reference system fonts or external URLs.
3. **Zero Emojis in UI:** Never render emojis anywhere in UI chrome, labels, status pills, or mock fixtures—use crisp SVGs/icons from `apps/ui/src/assets/icons/` exclusively.
4. **Strict Monochrome + Crimson Red:** Follow `--bg-canvas: #000000`, Liquid Glass tokens (`--glass-bg`, `--glass-border`, `--glass-specular-top`), `#FFFFFF`/`#000000` active pills, and reserve `--danger-*` reds strictly for destructive or high-risk actions.
5. **Single Shared `RpcClient`:** Feature modules (`left-sidebar/`, `main-content/`, `right-sidebar/`, `settings/`, `titlebar/`, `remote/`) MUST import `getRpc()` from `../shared/rpc.js` inside their own `ipc.ts`—never access `__TAURI_INTERNALS__`, `acquireVsCodeApi`, or `chrome.runtime` directly.

---

## 2. The One Rule: Mock Strictly Behind `RawRpcTransport`

When building `apps/ui/` before `operon-rs` and `operon-bridge` handlers are implemented, **all dummy data and simulated streaming MUST live exclusively behind a mock `RawRpcTransport` in `apps/ui/src/ts/shared/`**—never inside feature UI modules:

```text
Feature Modules (`left-sidebar/`, `main-content/`, `right-sidebar/`, `settings/`, `titlebar/`)
       │   • 100% real production code using `getRpc().call(...)` & `getRpc().onNotification(...)`
       │   • Zero `if (IS_MOCK)` branches, zero hardcoded fixture arrays
       ▼
`apps/ui/src/ts/shared/rpc.ts` (`RpcClient` singleton initialized once in `app.ts`)
       │
       ├── Normal Runtime ──► `createHostTransport(host)` (Tauri IPC / VS Code / Chrome)
       │
       └── Mock Mode (`?mock=1`) ──► `createMockTransport(host)` (`apps/ui/src/ts/shared/mockTransport.ts`)
                                          • Stateful in-memory fixtures matching `docs/*.md` schemas
                                          • Simulates `session.event` & `storage.changed` streams
```

### Forbidden Anti-Patterns (Never Do These)

* **Never** put `if (mock)` or dummy arrays inside `left-sidebar/`, `main-content/`, `right-sidebar/`, `settings/`, or `titlebar/`.
* **Never** invent temporary RPC method names (e.g., `getChats`, `sendPrompt`) that differ from [docs/RPC-AND-TRANSPORTS.md](RPC-AND-TRANSPORTS.md). Use the exact canonical methods (`session.list`, `session.get`, `session.create`, `session.send`, `session.cancel`, `session.rollback`, `session.fork`, `session.feedback`, `approval.respond`, `ask.respond`, `settings.get`, `settings.save_*`, `provider.list`, `provider.discover`, `auth.*`, `sync.now`, `remote.*`).
* **Never** reshape schemas for mock convenience (e.g., returning a flat string instead of `ContentBlock[]` or omitting `work_spans`, `sources`, `initial_snapshot`, or `active_from_message_index`).
* **Never** silently fall back to mock data when a real native host (`Tauri`, `VS Code`, `Chrome`) is present without `?mock=1`—real transport failures must surface loudly so integration bugs are caught immediately.

### Swap-Out Guarantee

When `operon-rs` + `operon-bridge` implement an RPC handler, **zero lines of feature UI code change**. Running without `?mock=1` immediately routes the exact same UI calls through the live Rust backend.

---

## 3. `RpcClient` Notification & Transport Contract (`apps/ui/src/ts/shared/rpc.ts`)

Extend `RawRpcTransport` and `RpcClient` cleanly in `apps/ui/src/ts/shared/rpc.ts` so both real host bridges and `mockTransport.ts` share identical request/response + push-notification semantics:

```typescript
export interface RawRpcTransport {
  readonly label: string;
  sendRaw(payload: string): Promise<string>;
  /** Subscribe to unsolicited JSON-RPC 2.0 notifications (`session.event`, `storage.changed`). */
  onNotification?(handler: (rawNotification: string) => void): () => void;
}
```

* **`RpcClient.call<TResult>(method, params)`:** Sends `{ jsonrpc: "2.0", id, method, params }` and resolves `result` or rejects on `error`.
* **`RpcClient.onNotification<TParams>(method, handler)`:** Registers typed listeners for unsolicited server notifications (`{ jsonrpc: "2.0", method, params }`), returning an unsubscribe function so views/sessions clean up listeners without leaks.
* **`apps/ui/src/ts/shared/types.ts`:** Houses the canonical TypeScript types matching `docs/STORAGE-WORKSPACE-AND-MEMORY.md`, `docs/PERMISSION-and-TOOLS.md`, `docs/SYSTEM-PROMPT-AND-SESSIONS.md`, and `docs/RPC-AND-TRANSPORTS.md`—shared by both feature modules and `mockTransport.ts`.

---

## 4. `mockTransport.ts` Activation & Fixture Requirements

### 4.1 Explicit Activation (`?mock=1`)

* In `createHostTransport(host)` (`apps/ui/src/ts/shared/rpc.ts`):
  * If `new URLSearchParams(location.search).get("mock") === "1"`, return `createMockTransport(host)`.
  * Combine with `?host=mobile|desktop|vscode|chrome` (already supported by `detectHost` in [apps/ui/src/ts/shared/host.ts](file:///d:/Operon/apps/ui/src/ts/shared/host.ts)) so every surface layout can be previewed deterministically (e.g., `?host=mobile&mock=1`, `?host=chrome&mock=1`).
  * Without `?mock=1`, Tauri/VS Code/Chrome always use their real native bridge, and standalone browser previews fail explicitly (`No native bridge found...`).

### 4.2 Required Stateful Mock Coverage

`apps/ui/src/ts/shared/mockTransport.ts` should maintain an **in-memory state store** initialized with spec-exact fixtures so interactive UI flows work end-to-end:

1. **`index.json` + Sessions (`session.list`, `session.get`, `session.create`, `session.delete`, `session.rename`, `session.pin`, `session.archive`):**
   * At least one **AI Research** session (`res_<ULID>`, with `sources` + `[[1]]`, `[[2]]` citations and `work_spans`),
   * One **Work** session (`wrk_<ULID>`, with `thinking`, `tool_use`/`tool_result`, `todos`, `sub_<ULID>.json` trace, `compaction` divider, `PLAN.md`/`SUMMARY.md`),
   * One **Channel** session (`chn_<ULID>`, `channel: "whatsapp"`, `role: "guest"`).
2. **Simulated Streaming Turn (`session.send` / `session.cancel`):**
   * Immediately returns `{ accepted: true }`, then pushes timed `session.event` notifications (`WorkSpanTick` $\rightarrow$ `ThinkingDelta` $\rightarrow$ `ToolCallStart`/`ArgsReady`/`Result` $\rightarrow$ `TextDelta` $\rightarrow$ `WorkSpanClosed` $\rightarrow$ `TokenUsageUpdated` $\rightarrow$ `TurnComplete` $\rightarrow$ `Done`), supporting mid-stream cancellation via `session.cancel`.
3. **Interactive Pause/Resume (`approval.respond`, `ask.respond`):**
   * Supports triggering `AskQuestion` (2–4 options + automatic `"Other"`) and `ApprovalRequired` / `OutOfBoundsDirPrompt` (`Allow`, `Deny`, `Allow Once`, `Allow & Add to Allowlist`), resuming the simulated turn upon response.
4. **History Mutations (`session.rollback`, `session.fork`, `session.feedback`):**
   * Updates in-memory messages, `forked_from`, `like`/`dislike` toggles, and `index.json`, emitting `storage.changed` notifications just like the real Rust watcher.
5. **Settings, Providers & Remote (`settings.*`, `provider.*`, `auth.*`, `sync.now`, `remote.*`):**
   * Persists changes in memory across Settings tab switches using exact `config.json`, `profile.json`, `permissions.json` (`owner` + `guest` + `browser_tools` + `mcp_tools`), `channels.json`, `mcp.json`, `cron.json`, and `memory/{owner|guest}/*.md` schemas.
   * When `host === "mobile"`, `remote.devices` returns realistic paired Desktop / VS Code mock hosts so the **Remote Cockpit** UI can be tested end-to-end.

---

## 5. Host Surface Capability Matrix (`<html data-host="...">`)

Every UI component adapts strictly via `data-host` CSS rules and capability flags—never separate HTML bundles:

| Surface (`data-host`) | Sidebar Layout | Local Modes | Host-Specific UI Elements |
| :--- | :--- | :--- | :--- |
| **`desktop`** | Docked collapsible sidebar | `AI Research` + `Work` | Workspace folder picker, Channels, MCP, Cron, Desktop approvals |
| **`mobile`** | Overlay drawer | `AI Research` (local) | **Remote Cockpit** (paired Desktop/VS Code switcher + remote approval cards); hides local shell/workspace/MCP/Channels |
| **`vscode`** | Overlay drawer | `AI Research` + `Work` | Active IDE workspace badge; **hides** WhatsApp/Telegram Channels & consumer automations |
| **`chrome`** | Overlay drawer (narrow side panel) | `AI Research` + `Work` | Active browser tab / co-pilot context; `profile.json` autofill controls |

---

## 6. Verification Checklist for UI Sessions

After any change in `apps/ui/`:

1. Run `npm run typecheck` inside `apps/ui/` (zero TypeScript errors).
2. Run `npm test` inside `apps/ui/` (`host-and-rpc.test.ts` + new unit tests covering `mockTransport.ts`, notification routing, citation parsing, and UI state helpers).
3. Run `npm run build` inside `apps/ui/` (verifies `apps/ui/dist/` builds cleanly).
4. When verifying host staging (`apps/vscode`, `apps/chrome`, `apps/tauri`), run `node scripts/build-all.mjs` from the repo root.
