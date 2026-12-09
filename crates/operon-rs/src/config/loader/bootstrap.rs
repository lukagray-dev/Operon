//! Idempotent first-boot routine creating `~/.operon/` directories, default JSON configs, and starter `SOUL.md`/`MEMORY.md`.
//!
//! What this file does:
//! - Ensures `config/`, `memory/`, `workspace/`, and `sessions/{research,work,connectors}/` exist.
//! - Seeds `permissions.allowed_directories = ["~/.operon/workspace"]`.
//! - Creates default `SOUL.md` and `MEMORY.md` templates inside `memory/`.
//!
//! How it connects:
//! - Uses `config::paths`, `config::atomic`, and `config::schema`.
