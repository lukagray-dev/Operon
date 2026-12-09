//! Deterministic `initial_snapshot` & system prompt builder for Work, Connector, Chrome, and AI Research modes.
//!
//! What this file does:
//! - Work/Connector: Master Instructions + `SOUL.md` + `<workspace_dir>/AGENTS.md` (or `OPERON.md`) + `Workspace`/`Date & Time` footer.
//! - Chrome (`host == "chrome"`): injects active tab context & Owner `profile.json` autofill summary.
//! - AI Research (`mode == "research"`): Research Master Instructions + Owner `SOUL.md` + strict `[web_search, web_fetch, ask_question]` tool list.
