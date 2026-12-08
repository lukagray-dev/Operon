//! Schema for `~/.operon/config/channels.json` (WhatsApp, Telegram, Discord, Slack & Feishu connector settings + `owner_allowlist`).
//!
//! How it connects:
//! - Read by `channels::router` to decide whether an incoming sender resolves to `Owner` or `Guest`.
