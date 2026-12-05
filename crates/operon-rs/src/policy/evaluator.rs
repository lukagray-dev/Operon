//! 5-step `PermissionEvaluator` decision pipeline (`Allow` | `Ask` | `Deny`).
//!
//! What this file does:
//! - Step 0: Exempt built-ins (`ask_question` always allowed; `todo_*` allowed when `tools_enabled == true`),
//!   and fail-closed `DENY` on `browser_*` for `role == "guest"` or when no `BrowserHost` is present (Mobile).
//! - Step 1: Master kill switch (`profiles[role].tools_enabled`).
//! - Step 2: Directory boundary check via `policy::path_guard` (for `fs_tools` only).
//! - Step 3: Category mode (`allow_all` / `ask_all` / `deny_all` / `custom`) & per-tool lookup (fail closed if unknown).
//! - Step 4: Action dispatch (`allow`, `ask`, `deny`).
//!
//! How it connects:
//! - Reads `config::schema::permissions` and delegates path checks to `policy::path_guard` & prompts to `policy::approval`.
