//! Inbound `SessionCommand` inspection and cooperative cancellation helpers.
//!
//! What this file does:
//! - Polls `mpsc::Receiver<SessionCommand>` without blocking when checking for `Cancel`.
//! - Will also route `AskResponse` and `Approve`/`Deny` replies in Phases 4 & 5.

use tokio::sync::mpsc;

use crate::events::SessionCommand;

/// Checks non-blockingly whether a [`SessionCommand::Cancel`] has arrived.
pub fn poll_cancelled(cmd_rx: &mut mpsc::Receiver<SessionCommand>) -> bool {
    while let Ok(cmd) = cmd_rx.try_recv() {
        if matches!(cmd, SessionCommand::Cancel) {
            return true;
        }
    }
    false
}
