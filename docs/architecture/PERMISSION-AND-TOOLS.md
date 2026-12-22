# Operon Permission & Tools Mapping

This document defines the canonical security, directory sandboxing, and tool execution policy for **Operon's agentic Work and Connector workflows (`crates/operon-rs`)**, persisted locally at `~/.operon/config/permissions.json` and synchronized across devices via the user's hidden Google Drive `appDataFolder` (see `docs/STORAGE-WORKSPACE-AND-MEMORY.md`).

> **Scope Note (AI Research Isolation):** `permissions.json` and `PermissionEvaluator` govern `Operon Work` and allowlisted MCP Connector sessions (`mode == "work"`), **not** `Operon AI Research` (`mode == "research"` in `crates/operon-rs`), which operates outside `permissions.json` and unconditionally loads only `web_search`, `web_fetch`, and `ask_question` with `"permission": "allow"`.

## Core Security Principles

1. **Single-Owner Allowlist Trust Model (Zero Untrusted Guests):** Operon runs exclusively for the device **Owner**. Any inbound MCP connector configured with `inbound.enabled: true` checks incoming sender identifiers against `inbound.allowlist` in `config/mcp.json` **before** creating or resuming a session—messages from unlisted senders are silently dropped so untrusted external users never trigger LLM turns or tools.
2. **Master Kill Switch (`tools_enabled`):** A top-level `tools_enabled` boolean controls all agentic tool execution. When `false`, all tools are disabled and the agent operates strictly in text-only conversation mode (except the built-in `ask_question` clarification prompt).
3. **Directory-Scoped Filesystem Access:** Every filesystem tool (`read_file`, `list_dir`, `glob_search`, `grep_search`, `write_file`, `edit_file`, `view_media`) is strictly confined to paths listed in `allowed_directories` (which includes `~/.operon/workspace` and any allowlisted project `workspace_dir`, where workspace-local `.operon/` plan/summary artifacts also live). Any out-of-bounds target triggers an interactive out-of-bounds directory approval prompt.
4. **Three-State Decision Engine:** Every tool and MCP server resolves to one of three deterministic states:
   * `"allow"` — Executes immediately without user interruption.
   * `"ask"` — Pauses execution and dispatches a human-in-the-loop approval prompt to the user.
   * `"deny"` — Immediately blocks execution and returns a structured policy-denial message to the LLM.

## Canonical Schema (`~/.operon/config/permissions.json`)

**Implementation Note:** The `#` comments below are included for documentation clarity. On disk, `~/.operon/config/permissions.json` is stored as standard comment-free JSON for `serde_json` parsing in `operon-rs`.

```json
{
  "version": 1,

  # Master toggle for agentic tools; when `false`, Work acts as pure chat (`ask_question` exempt).
  "tools_enabled": true,

  # Directories that `operon-rs` is allowed to read/modify.
  # Pre-populated with `~/.operon/workspace` on first boot; grows on "Allow & Add to Allowlist".
  "allowed_directories": [
    "~/.operon/workspace",
    "D:\\Project X",
    "~/books/example"
  ],

  # Tools that depend on a directory path (defaults to `ask_all`)
  "fs_tools": {
    "mode": "custom",
    "read_file": "allow",
    "write_file": "allow",
    "edit_file": "ask",
    "grep_search": "allow",
    "glob_search": "allow",
    "list_dir": "ask",
    "view_media": "allow"
  },

  # Tools that don't depend on a directory path (defaults to `ask_all`)
  "global_tools": {
    "mode": "custom",
    "web_search": "allow",
    "web_fetch": "allow",
    "run_command": "ask",
    "subagent": "allow",
    "memory_search": "allow",
    "memory_read": "allow",
    "memory_write": "allow",
    "memory_edit": "ask",
    "memory_list": "allow",
    "memory_delete": "deny"
  },

  # Browser automation tools (defaults to `ask_all`; omitted on mobile)
  "browser_tools": {
    "mode": "custom",
    "browser_tabs": "allow",
    "browser_navigate": "ask",
    "browser_snapshot": "allow",
    "browser_click": "ask",
    "browser_fill": "ask",
    "browser_scroll": "allow"
  },

  # Per-server MCP tool permissions (each newly connected server in `config/mcp.json` defaults to `ask_all`)
  "mcp_tools": {
    "servers": {
      "mcp_github": {
        "mode": "custom",
        "search_issues": "allow",
        "create_issue": "ask",
        "delete_repo": "deny"
      },
      "mcp_calendar": {
        "mode": "custom",
        "list_events": "allow",
        "create_event": "ask"
      }
    }
  }
}
```

## Permission Categories

### Master Toggle (`tools_enabled`)

* **`tools_enabled`** *(Default: `true`)*: Controls whether `operon-rs` can invoke any tool during Work and allowlisted Connector sessions. Toggling this to `false` in Settings turns Operon Work into a pure conversational assistant without losing saved per-tool preferences.

### Directory Allowlist (`allowed_directories`)

* **Allowlist:** `allowed_directories` defines the root folders `operon-rs` can touch. Initialized with `["~/.operon/workspace"]` on first boot and updated whenever the user chooses **Allow & Add to Allowlist** on an out-of-bounds directory prompt or edits it in Settings.
* **Cross-OS Sync Resilience:** Because `config/permissions.json` syncs across Windows, macOS, Linux, Android, and iOS, entries whose root path does not exist on the current OS are skipped during evaluation and preserved verbatim when saving `permissions.json`.

## Rust Enforcement Pipeline (`crates/operon-rs`)

Every tool call passes through a centralized `PermissionEvaluator` gate in `operon-rs` before execution:

```text
Tool Call Request (tool_name, args)
       │
       ▼
[0. Built-in Exemptions & Host Scope]
       │  • `ask_question` ──► ALLOW immediately (even if `tools_enabled == false`)
       │  • `todo_create` / `todo_update` / `todo_list` & `create_plan` (when Plan mode is active):
       │       ├── If `tools_enabled == true`  ──► ALLOW immediately
       │       └── If `tools_enabled == false` ──► DENY
       │  • `browser_*` tools:
       │       ├── If no `BrowserHost` backend (e.g., Mobile) ──► DENY
       │       └── Otherwise ──► CONTINUE
       │  • All other tools ──► CONTINUE
       ▼
[1. Master Kill Switch]
       │  • If `tools_enabled == false` ──► DENY
       │  • If `tools_enabled == true`  ──► CONTINUE
       ▼
[2. Directory Boundary Check] (for `fs_tools` only)
       │  • Expand `~` and resolve symlinks via `std::fs::canonicalize()`
       │    (skipping entries from other OS devices that do not exist locally)
       │  • If canonical path starts with an entry in `allowed_directories` ──► CONTINUE
       │  • For read-only `fs_tools` (`read_file`, `grep_search`, `glob_search`, `list_dir`, `view_media`):
       │       └── If canonical path is inside an enabled connector skill dir under `~/.operon/mcp/installed/`
       │           (and NOT inside `~/.operon/memory/`) ──► CONTINUE (Step 3 still enforces `fs_tools` rules)
       │  • Mutating tools (`write_file`, `edit_file`) and `run_command` `cwd` never receive skill exemptions
       │  • If out-of-bounds ──► Suspend & dispatch Out-of-Bounds Directory Prompt:
       │       ├── Allow & Add to Allowlist ──► Append canonical root to `config/permissions.json` & CONTINUE
       │       ├── Allow Once               ──► Approve single invocation only (not cached) & CONTINUE
       │       └── Deny                     ──► DENY
       ▼
[3. Rule Resolution]
       │  • Check group `mode` ("allow_all" | "ask_all" | "deny_all" | "custom")
       │  • If `mode == "custom"`, look up tool key (or `mcp_tools.servers[mcp_id][tool_name]`)
       │  • If unknown tool/directory: fail closed (`DENY`)
       ▼
[4. Action Dispatch]
       ├── "allow" ──► Execute tool immediately
       ├── "deny"  ──► Return structured `PermissionDenied` message to LLM
       └── "ask"   ──► Suspend task & dispatch per-tool approval request
```

### Approval Routing

#### Out-of-Bounds Directory Prompts (Step 2)

When a session invokes an `fs_tool` on a path outside `allowed_directories` (such as opening a new project folder or accessing an external path mid-session), the active surface renders a 3-choice prompt:

1. **Allow & Add to Allowlist:** Canonicalizes the target project/directory root, persists it into `allowed_directories` in `~/.operon/config/permissions.json`, and proceeds to Step 3.
2. **Allow Once:** Approves **strictly that single tool call** in memory with zero session-level caching. Any subsequent tool call targeting that out-of-bounds path triggers the prompt again.
3. **Deny:** Blocks the operation and returns a structured `PermissionDenied` message to the LLM.

#### Per-Tool `"ask"` Triggers (Step 4)

* Renders an approval prompt in the active surface (Desktop, VS Code, Chrome, or Mobile Remote Cockpit) — and forwards high-priority approval alerts when an inbound MCP connector session is waiting — with **Allow** or **Deny** controls.

## Tools Mapping

**Category Modes (`mode`):** Each tool group (`fs_tools`, `global_tools`, `browser_tools`, and each `mcp_tools.servers.<mcp_id>` entry) supports `"allow_all"`, `"ask_all"`, `"deny_all"`, or `"custom"`. Setting `"mode": "custom"` evaluates each individual tool key; preset modes override individual keys in that group without erasing them.

### Filesystem Tools (`fs_tools`)

Controls local file and directory operations within `allowed_directories` (and blocks access to `~/.operon/memory/` unless explicitly allowlisted; see `docs/TOOLS-AND-RESEARCH.md` for full schemas):

* `read_file` — Read a single UTF-8 text file with numbered lines and optional `start_line` / `end_line` range. (Legacy `read_files` keys in `permissions.json` migrate automatically to `read_file`.)
* `write_file` — Atomically create a single file (safe default), overwrite (`overwrite: true`), or append (`append: true`).
* `edit_file` — Atomically apply surgical multi-hunk `old_string` $\rightarrow$ `new_string` edits to a single existing file (all-or-nothing per file).
* `grep_search` — Search file contents in a directory or file using Rust regex patterns, respecting `.gitignore`.
* `glob_search` — Find files matching filename glob patterns, respecting `.gitignore`.
* `list_dir` — List directory contents with type tags and sizes, respecting `.gitignore`.
* `view_media` — Load a single supported image or video file into multimodal visual context (omitted on non-vision models).

### Global Tools (`global_tools`)

Tools that do not depend on a local workspace directory path:

* `web_search` / `web_fetch` — Grounded internet queries and webpage retrieval.
* `run_command` — Non-interactive shell command execution on the host OS (including file deletion via `rm` / `del`), with optional `wait_ms` and `is_daemon` backgrounding.
* `manage_task` — Independently permissioned tool to `list`, inspect (`status`), `send_input`, or `kill` background shell tasks started by `run_command` in the current session.
* `memory_search` / `memory_read` / `memory_write` / `memory_edit` / `memory_list` / `memory_delete` — Persistent memory operations strictly scoped to `~/.operon/memory/`.
* `subagent` — Spawns an isolated worker agent on a separate thread (`<subagent-session-id>.json` inside the active session bundle) to handle delegated subtasks. Inherits the parent session's `PermissionEvaluator` rules, `allowed_directories`, and approval routing.

### Browser Tools (`browser_tools`)

Browser automation tools executed through `BrowserHost` via Chrome Native Messaging (`host == "chrome"`) or Desktop CDP / an attached Chrome bridge (`host == "desktop"`, `vscode`, etc.). Automatically omitted on Mobile (and automatically backfilled on non-mobile hosts when loading/saving a `permissions.json` synced from Mobile or an older version):

* `browser_tabs` — List open tabs, switch the active tab, open a new tab, or close a tab.
* `browser_navigate` — Navigate a tab to an HTTP(S) URL or trigger `back`, `forward`, or `reload`.
* `browser_snapshot` — Capture clean page text, interactive accessibility-tree element refs (`[e1]..[eN]`), and an optional screenshot.
* `browser_click` — Click, focus, or toggle an element ref (`[eN]`) with an optional key press.
* `browser_fill` — Batch-fill multiple form inputs/selects (`[{ ref, value }]`), supporting `config/profile.json` autofill data.
* `browser_scroll` — Scroll the viewport or a scrollable element ref (`up`, `down`, `top`, `bottom`).

### MCP Connectors (`mcp_tools`)

When a prebuilt MCP connector is configured in `~/.operon/config/mcp.json`, `operon-rs` registers the server under `mcp_tools.servers.<mcp_id>`. Settings can discover its available tools via `tools/list` for per-tool permission setup. Model-facing tool definitions are loaded on demand through [`load_mcp_tools`](TOOLS-AND-RESEARCH.md#39-on-demand-mcp-session-tools-session_toolsmcp).

* **Initial Defaults:** Newly registered MCP servers initialize with `"mode": "ask_all"`, with all discovered tool keys populated underneath.
* **Granular Per-Tool Control:** Each exposed tool appears grouped under its MCP server in the Permissions UI; toggling an individual tool automatically switches that server's `mode` to `"custom"` so the user can independently set `"allow"`, `"ask"`, or `"deny"` per tool.
* **Loading & Execution:** Both the model's loader and the input panel's MCP slash selection omit tools that resolve to `"deny"`. Before `tools/call`, `PermissionEvaluator` uses the original server ID and tool name behind the namespaced identifier and applies the existing approval flow for `"ask"`.

### Built-in Session Tools (Exempt from Per-Tool Rules)

Internal orchestration and conversational tools have no external filesystem, shell, network, or long-term memory side effects. They are omitted from `config/permissions.json` and hidden from the Settings UI to avoid unnecessary configuration clutter:

* `ask_question` — **Always allowed**, even when `tools_enabled` is `false`. Pauses the current turn to render a structured clarification prompt directly to the active session.
* `todo_create` / `todo_update` / `todo_list` — Manages transient task-list state inside the active session bundle (`~/.operon/sessions/.../<session-id>/<session-id>.json`). Implicitly `"allow"` whenever `tools_enabled` is `true`, and blocked when `tools_enabled` is `false` so pure text-only mode remains strictly conversational.
* `create_plan` — Turn-scoped planning tool **only loaded when the user selects `/plan` (Plan mode)** on a prompt (`tools_enabled == true`, Work/Connector modes). Writes the structured Markdown plan into `<workspace_dir>/.operon/` (falling back to `~/.operon/workspace/.operon/` when `workspace_dir` is `null`) and returns the created file path so subsequent normal turns can update it and write `SUMMARY.md` via standard `fs_tools`.

## UI & Design System Alignment (`apps/ui/`)

In accordance with `docs/UI-PREFERANCES.md`, the **Permissions** panel in Settings renders inside a Liquid Glass surface (`--glass-bg`, `--radius-panel: 24px`, `--glass-specular-top`) using strict monochrome controls and semantic Crimson Red warnings:

* **Master Toggle (`Tools Enabled`):** Prominent switch at the top of Permissions to pause/resume all tool execution without erasing per-tool settings.
* **Directory Allowlist Manager:** Displays canonical folder paths in `--mono-font` (`KodeMono`) with `+ Add Directory` and remove buttons (plus default workspace selector synced with `config/config.json`).
* **Three-State Segmented Controls (`Allow` | `Ask` | `Deny`):**
  * `"allow"` — Monochrome active pill (`#FFFFFF` background, `#000000` text).
  * `"ask"` — Translucent glass highlight indicating interactive confirmation.
  * `"deny"` — Semantic Crimson Red tint (`--danger-glass` fill with `--danger-border`).
* **High-Risk Guardrail Warnings:** Setting `run_command`, `write_file`, `edit_file`, `browser_click`, `browser_fill`, `browser_navigate`, or destructive MCP tools to `"allow"` renders a Crimson Red (`--danger-base: #D70015`) warning banner alerting the user to host-machine or browser-session exposure.
