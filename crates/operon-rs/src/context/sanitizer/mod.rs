//! Pure pre-flight message sanitizer (zero I/O) run before every LLM request.
//!
//! How it connects:
//! - Called by `session::runner::loop_impl` on `messages[active_from_message_index..]` before `context::normalize`.

pub mod integrity;
pub mod orphans;
pub mod timestamp;
