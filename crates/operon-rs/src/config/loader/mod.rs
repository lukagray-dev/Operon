//! First-boot initialization and cross-OS safe configuration persistence.
//!
//! How it connects:
//! - Invoked once at engine startup before `session` or `sync` starts.

pub mod bootstrap;
pub mod persistence;
