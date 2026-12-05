//! Idempotent first-boot routine creating `~/.operon/` directories, default JSON configs, and starter `SOUL.md`/`MEMORY.md`.
//!
//! What this file does:
//! - Ensures `config/`, `memory/owner/`, `memory/guest/`, `workspace/`, and `sessions/{research,work,whatsapp,telegram}/` exist.
//! - Seeds `profiles.owner.allowed_directories = ["~/.operon/workspace"]` and locks `profiles.guest.tools_enabled = false`.
//! - Creates default `SOUL.md` and `MEMORY.md` templates in both `memory/owner/` and `memory/guest/`.
//!
//! How it connects:
//! - Uses `config::paths`, `config::atomic`, and `config::schema`.
