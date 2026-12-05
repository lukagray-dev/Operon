//! `OperonPaths` resolver for `~/.operon/` across Desktop (Windows/macOS/Linux) and Mobile.
//!
//! What this file does:
//! - Resolves root data directory (`dirs::home_dir().join(".operon")` or mobile app-private dir),
//!   `config/*.json`, `memory/{owner|guest}/`, `workspace/`, and `sessions/{research|work|whatsapp|telegram}/`.
//! - Handles `~` tilde expansion cleanly across Windows and POSIX hosts.
//!
//! How it connects:
//! - Passed into `config::loader`, `session::store`, `tools::memory::guard`, and `policy::path_guard`.
