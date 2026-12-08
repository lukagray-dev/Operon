//! External messaging connectors (WhatsApp, Telegram, Discord, Slack, Feishu) for non-mobile hosts.
//!
//! How it connects:
//! - Reads `config::schema::channels` and dispatches incoming chats into `session::runner` with `Owner`/`Guest` isolation.

pub mod discord;
pub mod feishu;
pub mod router;
pub mod slack;
pub mod telegram;
pub mod whatsapp;
