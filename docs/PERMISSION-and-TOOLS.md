# Operon Permission & Tools Maping

This document defines the canonical security, directory sandboxing, and tool execution policy for **Operon**, persisted locally at `~/.operon/permissions.json` and synchronized across devices via the user's hidden Google Drive `appDataFolder`[cite: 2].

## **Core Security Principles**

1. **Master Kill Switch (`tools_enabled`):** Each profile (`owner` and `guest`) has a top-level `tools_enabled` boolean. When `false`, all tool execution is disabled for that profile and the agent operates strictly in text-only conversation mode.
2. **Directory-Scoped Filesystem Access:** Every filesystem tool (`read_files`, `edit_files`, `create_files`, `delete_files`, `grep_search`, `glob_search`, `list_dir`) is strictly confined to paths explicitly listed in that profile's `allowed_directories`.
3. **Three-State Decision Engine:** Every tool and MCP server resolves to one of three deterministic states:
   - `"allow"` — Executes immediately without user interruption.
   - `"ask"` — Pauses execution and dispatches a human-in-the-loop approval prompt to the **Owner**.
   - `"deny"` — Immediately blocks execution and returns a structured policy-denial message to the LLM.

## **Canonical Schema (`~/.operon/permissions.json`)**

> **Implementation Note:** The `#` comments below are included for documentation clarity. On disk, `~/.operon/permissions.json` is stored as standard comment-free JSON for `serde_json` parsing in `operon-common`[cite: 1, 2].

```json
{
  "version": 1,
  "profiles": {
    "owner": {
      # Owner's tool access is controllable from Settings.
      # Only when "true" can the agent invoke tools during Owner sessions; when "false", it acts as pure chat.
      "tools_enabled": true,

      # Directories that `operon-agent` is allowed to read/modify when the Owner is messaging.
      "allowed_directories": [
        "D:\\Project X",
        "~/books/example"
      ],

      # Tools that depend on a directory path (defaults to `ask_all` for owner)
      "fs_tools": {
        "mode": "custom",
        "read_files": "allow",
        "edit_files": "ask",
        "create_files": "allow",
        "grep_search": "allow",
        "glob_search": "allow",
        "list_dir": "ask"
      },

      # Tools that don't depend on a directory path (defaults to `ask_all` for owner)
      "global_tools": {
        "mode": "custom",
        "web_search": "allow",
        "web_fetch": "allow",
        "shell_command": "ask",
        "subagent": "allow",
        "memory_search": "allow",
        "memory_read": "allow",
        "memory_edit": "ask",
        "memory_list": "allow",
        "memory_delete": "deny"
      },

      # Per-server MCP tool permissions (each newly connected server defaults to `ask_all` for owner)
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
      # "false" by default so external WhatsApp/Telegram senders cannot trigger local tools.
      # The Owner can enable this in Settings if they want external guests/clients to use specific tools.
      "tools_enabled": false,

      # Directories `operon-agent` may touch when a Guest is messaging (controlled by Owner in Settings).
      "allowed_directories": [
        "~/project/example"
      ],

      # Tools that depend on a directory path (defaults to `deny_all` for guest)
      "fs_tools": {
        "mode": "custom",
        "read_files": "allow",
        "edit_files": "deny",
        "create_files": "deny",
        "grep_search": "allow",
        "glob_search": "allow",
        "list_dir": "allow"
      },

      # Tools that don't depend on a directory path (defaults to `deny_all` for guest)
      "global_tools": {
        "mode": "custom",
        "web_search": "allow",
        "web_fetch": "allow",
        "shell_command": "deny",
        "subagent": "deny",
        "memory_search": "deny",
        "memory_read": "deny",
        "memory_edit": "deny",
        "memory_list": "deny",
        "memory_delete": "deny"
      },

      # Per-server MCP tool permissions (each newly connected server defaults to `deny_all` for guest)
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

## **Permission Categories**

### Master Toggle (`tools_enabled`)

- **`profiles.owner.tools_enabled`** *(Default: `true`)*: Controls whether `operon-agent` can invoke any tool during Owner sessions. Toggling this to `false` in Settings turns Operon Work into a pure conversational assistant without losing saved per-tool preferences.
- **`profiles.guest.tools_enabled`** *(Default: `false`)*: Locked off by default so external WhatsApp/Telegram contacts cannot trigger local tools until the Owner explicitly enables Guest Tool Access in Settings.

### Directory Allowlist (`allowed_directories`)

- **Owner Allowlist:** `profiles.owner.allowed_directories` defines the root folders `operon-agent` can touch when the **Owner** is messaging.
- **Guest Allowlist:** `profiles.guest.allowed_directories` defines the root folders `operon-agent` can touch when a **Guest** is messaging.

## **Rust Enforcement Pipeline (`crates/operon-agent`)**

Every tool call passes through a centralized `PermissionEvaluator` gate in `operon-agent` before execution:

```text
Tool Call Request (role: Owner | Guest, tool_name, args)
       │
       ▼
[1. Master Kill Switch]
       │  • If `profiles[role].tools_enabled == false` ──► DENY
       │  • If `profiles[role].tools_enabled == true`  ──► CONTINUE
       ▼
[2. Directory Boundary Check] (for `fs_tools` only)
       │  • Expand `~` and resolve symlinks via `std::fs::canonicalize()`
       │  • If canonical path does not start with any entry in `profiles[role].allowed_directories` ──► DENY
       │  • If canonical path starts with an allowed entry ──► CONTINUE
       ▼
[3. Rule Resolution]
       │  • Check group `mode` ("allow_all" | "ask_all" | "deny_all" | "custom")
       │  • If `mode == "custom"`, look up tool key (or `mcp_tools.servers[mcp_id][tool_name]`)
       │  • If unknown tool/directory: fail closed (`DENY`)
       ▼
[4. Action Dispatch]
       ├── "allow" ──► Execute tool immediately
       ├── "deny"  ──► Return structured `PermissionDenied` message to LLM
       └── "ask"   ──► Suspend task & dispatch request to Owner
```

### Owner Approval Routing for `"ask"` Triggers

- **During Owner Sessions:** Renders an approval prompt in the active surface (Desktop, VS Code, Chrome, or Mobile Remote Cockpit) with two options: `Allow` or `Deny`.
- **During Guest Sessions (WhatsApp/Telegram, or other connectors):**
    1. Never sends the approval prompt to the external guest chat.
    2. Replies to the guest: *"Waiting for owner approval to complete this action."*
    3. Sends a high-priority approval card to **Operon Desktop** and the **Operon Mobile Remote Cockpit** (or the Owner's private WhatsApp/Telegram chat) with `Approve Once` / `Deny` controls.
    4. Automatically expires and defaults to `"deny"` after **5 minutes** if unanswered.

## Tools Mapping

**Category Modes (`mode`):** Each tool group (`fs_tools`, `global_tools`, and each `mcp_tools.servers.<mcp_id>` entry) supports `"allow_all"`, `"ask_all"`, `"deny_all"`, or `"custom"`. Setting `"mode": "custom"` evaluates each individual tool key; preset modes override individual keys in that group without erasing them.

### Filesystem Tools (`fs_tools`)

Controls local file and directory operations within `allowed_directories`:

- `read_files` — Read file contents.
- `edit_files` — Modify or patch existing files.
- `create_files` — Create new files.
- `grep_search` — Search file contents using text or regex patterns.
- `glob_search` — Find files matching filename patterns.
- `list_dir` — List directory contents.

### Global Tools (`global_tools`)

Tools that do not depend on a local directory path:

- `web_search` / `web_fetch` — Grounded internet queries and webpage retrieval.
- `shell_command` — Terminal command execution on the host OS.
- `memory_search` / `memory_read` / `memory_edit` / `memory_list` / `memory_delete` — Operations against `~/.operon/memory/` (`SOUL.md`, `MEMORY.md`, etc.).
- `subagent` — Spawns an isolated worker agent on a separate thread to handle delegated subtasks. Inherits the parent session's security context (`owner` or `guest`), enforcing the exact same `PermissionEvaluator` rules, `allowed_directories`, and approval routing as the spawning agent.

### MCP (`mcp_tools`)

When an MCP server is connected in Settings, `operon-agent` discovers its available tools via the MCP `tools/list` handshake and automatically registers the server under `mcp_tools.servers.<mcp_id>` (for both `owner` and `guest`).

- **Initial Defaults:** Newly registered MCP servers initialize with `"mode": "ask_all"` for `owner` and `"mode": "deny_all"` for `guest`, with all discovered tool keys populated underneath.
- **Granular Per-Tool Control:** Each exposed tool appears grouped under its MCP server in the Permissions UI; toggling an individual tool automatically switches that server's `mode` to `"custom"` so the Owner can independently set `"allow"`, `"ask"`, or `"deny"` per tool.

### Built-in Session Tools (Exempt from Per-Tool Rules)

Internal orchestration and conversational tools have no external filesystem, shell, network, or long-term memory side effects. They are omitted from `permissions.json` and hidden from the Settings UI to avoid unnecessary configuration clutter:

- `ask_question` — **Always allowed**, even when `tools_enabled` is `false`. Pauses the current turn to render a structured clarification prompt directly to the active chat participant (the Owner in Owner sessions, or the Guest in WhatsApp/Telegram sessions) rather than escalating out-of-band.
- `todo_create` / `todo_update` / `todo_list` — Manages transient task-list state inside the active session (`~/.operon/sessions/<session-id>.json`). Implicitly `"allow"` whenever `profiles[role].tools_enabled` is `true`, and blocked when `tools_enabled` is `false` so pure text-only mode remains strictly conversational.

## UI & Design System Alignment (`ui/`)

In accordance with `docs/UI-PREFERANCES.md`, the **Permissions** panel in Settings renders inside a Liquid Glass surface (`--glass-bg`, `--radius-panel: 24px`, `--glass-specular-top`) using strict monochrome controls and semantic Crimson Red warnings:

- **Profile Switcher (`Owner` | `External Guests`):** Switches between `profiles.owner` and `profiles.guest`, featuring a prominent master `tools_enabled` toggle at the top of each tab.
- **Directory Allowlist Manager:** Displays canonical folder paths in `--mono-font` (`KodeMono`) with `+ Add Directory` and remove buttons per profile.
- **Three-State Segmented Controls (`Allow` | `Ask` | `Deny`):**
- `"allow"` — Monochrome active pill (`#FFFFFF` background, `#000000` text).
- `"ask"` — Translucent glass highlight indicating interactive owner confirmation.
- `"deny"` — Semantic Crimson Red tint (`--danger-glass` fill with `--danger-border`).
- **High-Risk Guardrail Warnings:** Enabling `tools_enabled: true` on `guest` or setting `shell_command`, `delete_files`, or destructive MCP tools to `"allow"` renders a Crimson Red (`--danger-base: #D70015`) warning banner alerting the Owner to host-machine exposure.
