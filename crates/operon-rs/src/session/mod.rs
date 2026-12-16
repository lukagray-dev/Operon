//! Core agent runner, Git workspace helpers, and session bundle persistence across
//! Work, Connector, and AI Research modes.
//!
//! How it connects:
//! - Ties together `config`, `providers`, `context`, and `events`.
//! - Driven by `operon-bridge` (for UI surfaces), and later by `mcp::inbound` and `cron`.

pub mod lifecycle;
pub mod runner;
pub mod side_chat;
pub mod store;
pub mod workspace;

pub use lifecycle::LifecycleState;
pub use runner::{SessionRunner, TurnAttachment, TurnRequest};
pub use store::{
    CreateSessionRequest, FeedbackUpdateResult, SessionStore, fork_session, rollback_session,
    set_message_feedback,
};
pub use workspace::{WorkspaceBranchesResult, WorkspaceCheckoutResult};
