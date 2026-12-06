# Operon Permission & Tools Mapping

This document defines the canonical security, directory sandboxing, and tool execution policy for **Operon's agentic Work and Channel workflows (`crates/operon-rs`)**, persisted locally at `~/.operon/config/permissions.json` and synchronized across devices via the user's hidden Google Drive `appDataFolder` (see `docs/STORAGE-WORKSPACE-AND-MEMORY.md`).

> **Scope Note (AI Research Isolation):** `permissions.json` and `PermissionEvaluator` govern `Operon Work` and messaging channel sessions (`mode == "work"`), **not** `Operon AI Research` (`mode == "research"` in `crates/operon-rs`), which operates outside `permissions.json` and unconditionally loads only `web_search`, `web_fetch`, and `ask_question` with `"permission": "allow"`.

## Core Security Principles

1. **Master Kill Switch (`tools_enabled`):** Each profile (`owner` and `guest`) has a top-level `tools_enabled` boolean. When `false`, all agentic tool execution is disabled for that profile and the agent operates strictly in text-only conversation mode (except the built-in `ask_question` clarification prompt).
2. **Directory-Scoped Filesystem Access:** Every filesystem tool (`read_files`, `list_dir`, `glob_search`, `grep_search`, `write_file`, `edit_file`, `view_media`) is strictly confined to paths explicitly listed in that profile's `allowed_directories` (plus implicit access to the active session's own bundle directory). Guest sessions fail closed immediately on out-of-bounds paths, whereas Owner sessions trigger an interactive out-of-bounds directory approval prompt.
3. **Three-State Decision Engine:** Every tool and MCP server resolves to one of three deterministic states:
   * `"allow"` — Executes immediately without user interruption.
   * `"ask"` — Pauses execution and dispatches a human-in-the-loop approval prompt to the **Owner**.
   * `"deny"` — Immediately blocks execution and returns a structured policy-denial message to the LLM.

## Canonical Schema (`~/.operon/config/permissions.json`)

**Implementation Note:** The `#` comments below are included for documentation clarity. On disk, `~/.operon/config/permissions.json` is stored as standard comment-free JSON for `serde_json` parsing in `operon-rs`.

```json
{
  "version": 1,
  "profiles": {
    "owner": {
      # Owner's tool access is controllable from Settings.
      # Only when `true` can the agent invoke tools during Owner sessions; when `false`, it acts as pure chat.
      "tools_enabled": true,

      # Directories that `operon-rs` is allowed to read/modify when the Owner is messaging.
      # Pre-populated with `~/.operon/workspace` on first boot; grows when Owner selects "Allow & Add to Allowlist".
      "allowed_directories": [
        "~/.operon/workspace",
        "D:\\Project X",
        "~/books/example"
      ],

      # Tools that depend on a directory path (defaults to `ask_all` for owner)
      "fs_tools": {
        "mode": "custom",
        "read_files": "allow",
        "write_file": "allow",
        "edit_file": "ask",
        "grep_search": "allow",
        "glob_search": "allow",
        "list_dir": "ask",
        "view_media": "allow"
      },

      # Tools that don't depend on a directory path (defaults to `ask_all` for owner)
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

      # Owner-only browser automation tools (defaults to `ask_all` for owner; never exposed to guests or mobile)
      "browser_tools": {
        "mode": "custom",
        "browser_tabs": "allow",
        "browser_navigate": "ask",
        "browser_snapshot": "allow",
        "browser_click": "ask",
        "browser_fill": "ask",
        "browser_scroll": "allow"
      },

      # Per-server MCP tool permissions (each newly connected server in `config/mcp.json` defaults to `ask_all` for owner)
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
    },

    "guest": {
      # `false` by default so external WhatsApp/Telegram senders cannot trigger local tools.
      # The Owner can enable this in Settings if they want external guests/clients to use specific tools.
      "tools_enabled": false,

      # Directories `operon-rs` may touch when a Guest is messaging (empty `[]` by default; controlled by Owner in Settings).
      "allowed_directories": [],

      # Tools that depend on a directory path (defaults to `deny_all` for guest)
      "fs_tools": {
        "mode": "custom",
        "read_files": "allow",
        "write_file": "deny",
        "edit_file": "deny",
        "grep_search": "allow",
        "glob_search": "allow",
        "list_dir": "allow",
        "view_media": "deny"
      },

      # Tools that don't depend on a directory path (defaults to `deny_all` for guest)
      "global_tools": {
        "mode": "custom",
        "web_search": "allow",
        "web_fetch": "allow",
        "run_command": "deny",
        "subagent": "deny",
        "memory_search": "deny",
        "memory_read": "deny",
        "memory_write": "deny",
        "memory_edit": "deny",
        "memory_list": "deny",
        "memory_delete": "deny"
      },

      # Per-server MCP tool permissions (each newly connected server in `config/mcp.json` defaults to `deny_all` for guest)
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
  }
}
```

## Permission Categories

### Master Toggle (`tools_enabled`)

* **`profiles.owner.tools_enabled`** *(Default: `true`)*: Controls whether `operon-rs` can invoke any tool during Owner sessions. Toggling this to `false` in Settings turns Operon Work into a pure conversational assistant without losing saved per-tool preferences.
* **`profiles.guest.tools_enabled`** *(Default: `false`)*: Locked off by default so external WhatsApp/Telegram contacts cannot trigger local tools until the Owner explicitly enables Guest Tool Access in Settings.

### Directory Allowlist (`allowed_directories`)

* **Owner Allowlist:** `profiles.owner.allowed_directories` defines the root folders `operon-rs` can touch when the **Owner** is messaging. Initialized with `["~/.operon/workspace"]` on first boot and updated whenever the Owner chooses **Allow & Add to Allowlist** on an out-of-bounds directory prompt or changes in settings.
* **Guest Allowlist:** `profiles.guest.allowed_directories` defines the root folders `operon-rs` can touch when a **Guest** is messaging. Initialized as `[]` by default and paired with `workspace.guest_default_dir` in `config/config.json`.
* **Cross-OS Sync Resilience:** Because `config/permissions.json` syncs across Windows, macOS, Linux, Android, and iOS, entries whose root path does not exist on the current OS are skipped during evaluation and preserved verbatim when saving `permissions.json`.

## Rust Enforcement Pipeline (`crates/operon-rs`)

Every tool call passes through a centralized `PermissionEvaluator` gate in `operon-rs` before execution:

```text
Tool Call Request (role: Owner | Guest, tool_name, args)
       │
       ▼
[0. Built-in Exemptions & Role Scope]
       │  • `ask_question` ──► ALLOW immediately (even if `tools_enabled == false`)
       │  • `todo_create` / `todo_update` / `todo_list`:
       │       ├── If `profiles[role].tools_enabled == true`  ──► ALLOW immediately
       │       └── If `profiles[role].tools_enabled == false` ──► DENY
       │  • `browser_*` tools:
       │       ├── If `role == "guest"` or no `BrowserHost` backend (e.g., Mobile) ──► DENY
       │       └── Otherwise ──► CONTINUE
       │  • All other tools ──► CONTINUE
       ▼
[1. Master Kill Switch]
       │  • If `profiles[role].tools_enabled == false` ──► DENY
       │  • If `profiles[role].tools_enabled == true`  ──► CONTINUE
       ▼
[2. Directory Boundary Check] (for `fs_tools` only)
       │  • Expand `~` and resolve symlinks via `std::fs::canonicalize()`
       │    (skipping entries from other OS devices that do not exist locally)
       │  • If canonical path starts with an entry in `profiles[role].allowed_directories` ──► CONTINUE
       │  • If out-of-bounds and `role == "guest"` ──► DENY (fail closed immediately; no prompt)
       │  • If out-of-bounds and `role == "owner"` ──► Suspend & dispatch Out-of-Bounds Directory Prompt:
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
       └── "ask"   ──► Suspend task & dispatch per-tool approval request to Owner
```

### Owner Approval Routing

#### Out-of-Bounds Directory Prompts (Step 2 — Owner Sessions Only)

When an Owner session invokes an `fs_tool` on a path outside `profiles.owner.allowed_directories` (such as opening a new project folder or accessing an external path mid-session), the active surface renders a 3-choice prompt:

1. **Allow & Add to Allowlist:** Canonicalizes the target project/directory root, persists it into `profiles.owner.allowed_directories` in `~/.operon/config/permissions.json`, and proceeds to Step 3.
2. **Allow Once:** Approves **strictly that single tool call** in memory with zero session-level caching. Any subsequent tool call targeting that out-of-bounds path triggers the prompt again.
3. **Deny:** Blocks the operation and returns a structured `PermissionDenied` message to the LLM.

#### Per-Tool `"ask"` Triggers (Step 4)

* **During Owner Sessions:** Renders an approval prompt in the active surface (Desktop, VS Code, Chrome, or Mobile Remote Cockpit) with two options: **Allow** or **Deny**.
* **During Guest Sessions (WhatsApp, Telegram, or other connectors):**
  1. Never sends the approval prompt to the external guest chat.
  2. Replies to the guest: *"Waiting for owner approval to complete this action."*
  3. Sends a high-priority approval card to **Operon Desktop** and the **Operon Mobile Remote Cockpit** (or the Owner's allowlisted WhatsApp/Telegram chat) with **Approve Once** / **Deny** controls.
  4. Automatically expires and defaults to `"deny"` after **5 minutes** if unanswered.

## Tools Mapping

**Category Modes (`mode`):** Each tool group (`fs_tools`, `global_tools`, `browser_tools`, and each `mcp_tools.servers.<mcp_id>` entry) supports `"allow_all"`, `"ask_all"`, `"deny_all"`, or `"custom"`. Setting `"mode": "custom"` evaluates each individual tool key; preset modes override individual keys in that group without erasing them.

### Filesystem Tools (`fs_tools`)

Controls local file and directory operations within `allowed_directories` (and blocks access to `~/.operon/memory/` unless explicitly allowlisted; see `docs/TOOLS-AND-RESEARCH.md` for full schemas):

* `read_files` — Read UTF-8 file contents (with `#start-end` range support).
* `write_file` — Atomically create, overwrite, or append full files.
* `edit_file` — Atomically apply surgical `old_string` $\rightarrow$ `new_string` edits to existing files.
* `grep_search` — Search file contents using Rust regex patterns.
* `glob_search` — Find files matching filename glob patterns.
* `list_dir` — List directory contents with type tags and sizes.
* `view_media` — Load supported image or video files into multimodal visual context.

### Global Tools (`global_tools`)

Tools that do not depend on a local workspace directory path:

* `web_search` / `web_fetch` — Grounded internet queries and webpage retrieval.
* `run_command` — Non-interactive shell command execution on the host OS (including file deletion via `rm` / `del`).
* `memory_search` / `memory_read` / `memory_write` / `memory_edit` / `memory_list` / `memory_delete` — Role-isolated operations strictly scoped to `~/.operon/memory/owner/` (for Owner sessions) or `~/.operon/memory/guest/` (for Guest sessions).
* `subagent` — Spawns an isolated worker agent on a separate thread (`<subagent-session-id>.json` inside the active session bundle) to handle delegated subtasks. Inherits the parent session's security context (`owner` or `guest`), enforcing the exact same `PermissionEvaluator` rules, `allowed_directories`, and approval routing as the spawning agent.

### Browser Tools (`browser_tools` — Owner Only)

Owner-only browser automation tools executed through `BrowserHost` via Chrome Native Messaging (`host == "chrome"`) or Desktop CDP / an attached Chrome bridge (`host == "desktop"`, `vscode`, etc.). Automatically omitted on Mobile and hard-denied for all Guest sessions:

* `browser_tabs` — List open tabs, switch the active tab, open a new tab, or close a tab.
* `browser_navigate` — Navigate a tab to an HTTP(S) URL or trigger `back`, `forward`, or `reload`.
* `browser_snapshot` — Capture clean page text, interactive accessibility-tree element refs (`[e1]..[eN]`), and an optional screenshot.
* `browser_click` — Click, focus, or toggle an element ref (`[eN]`) with an optional key press.
* `browser_fill` — Batch-fill multiple form inputs/selects (`[{ ref, value }]`), supporting `config/profile.json` autofill data.
* `browser_scroll` — Scroll the viewport or a scrollable element ref (`up`, `down`, `top`, `bottom`).

### MCP (`mcp_tools`)

When an MCP server is configured in `~/.operon/config/mcp.json` and connected in Settings, `operon-rs` discovers its available tools via the MCP `tools/list` handshake and automatically registers the server under `mcp_tools.servers.<mcp_id>` (for both `owner` and `guest`).

* **Initial Defaults:** Newly registered MCP servers initialize with `"mode": "ask_all"` for `owner` and `"mode": "deny_all"` for `guest`, with all discovered tool keys populated underneath.
* **Granular Per-Tool Control:** Each exposed tool appears grouped under its MCP server in the Permissions UI; toggling an individual tool automatically switches that server's `mode` to `"custom"` so the Owner can independently set `"allow"`, `"ask"`, or `"deny"` per tool.

### Built-in Session Tools (Exempt from Per-Tool Rules)

Internal orchestration and conversational tools have no external filesystem, shell, network, or long-term memory side effects. They are omitted from `config/permissions.json` and hidden from the Settings UI to avoid unnecessary configuration clutter:

* `ask_question` — **Always allowed**, even when `tools_enabled` is `false`. Pauses the current turn to render a structured clarification prompt directly to the active chat participant (the Owner in Owner sessions, or the Guest in WhatsApp/Telegram sessions) rather than escalating out-of-band.
* `todo_create` / `todo_update` / `todo_list` — Manages transient task-list state inside the active session bundle (`~/.operon/sessions/.../<session-id>/<session-id>.json`). Implicitly `"allow"` whenever `profiles[role].tools_enabled` is `true`, and blocked when `tools_enabled` is `false` so pure text-only mode remains strictly conversational.

## UI & Design System Alignment (`apps/ui/`)

In accordance with `docs/UI-PREFERANCES.md`, the **Permissions** panel in Settings renders inside a Liquid Glass surface (`--glass-bg`, `--radius-panel: 24px`, `--glass-specular-top`) using strict monochrome controls and semantic Crimson Red warnings:

* **Profile Switcher (`Owner` | `External Guests`):** Switches between `profiles.owner` and `profiles.guest`, featuring a prominent master `tools_enabled` toggle at the top of each tab.
* **Directory Allowlist Manager:** Displays canonical folder paths in `--mono-font` (`KodeMono`) with `+ Add Directory` and remove buttons per profile (plus default workspace selectors synced with `config/config.json`).
* **Three-State Segmented Controls (`Allow` | `Ask` | `Deny`):**
  * `"allow"` — Monochrome active pill (`#FFFFFF` background, `#000000` text).
  * `"ask"` — Translucent glass highlight indicating interactive owner confirmation.
  * `"deny"` — Semantic Crimson Red tint (`--danger-glass` fill with `--danger-border`).
* **High-Risk Guardrail Warnings:** Enabling `tools_enabled: true` on `guest` or setting `run_command`, `write_file`, `edit_file`, `browser_click`, `browser_fill`, `browser_navigate`, or destructive MCP tools to `"allow"` renders a Crimson Red (`--danger-base: #D70015`) warning banner alerting the Owner to host-machine or browser-session exposure.
