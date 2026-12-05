//! External messaging connectors (WhatsApp, Telegram) for non-mobile hosts.
//!
//! How it connects:
//! - Reads `config::schema::channels` and dispatches incoming chats into `session::runner` with `Owner`/`Guest` isolation.

pub mod router;
pub mod telegram;
pub mod whatsapp;
