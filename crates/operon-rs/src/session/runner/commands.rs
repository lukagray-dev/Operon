//! Inbound `SessionCommand` inspection, cooperative cancellation, and interactive
//! `ask_question` / `approval.respond` suspension helpers.
//!
//! What this file does:
//! - Polls `mpsc::Receiver<SessionCommand>` non-blockingly for `Cancel`.
//! - Suspends execution via `wait_for_ask_response` until a matching
//!   `SessionCommand::AskResponse` arrives or the user cancels.
//! - Suspends execution via `wait_for_approval_response` until a matching
//!   `SessionCommand::{Approve, Deny, AllowDirectoryOnce, AllowAndAddDirectory}` arrives.

use tokio::sync::mpsc;

use crate::events::SessionCommand;

/// Outcome of awaiting user input during an `ask_question` pause.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AskWaitOutcome {
    /// User answered the clarification question.
    Answered(String),
    /// User cancelled the active turn (or the command channel closed).
    Cancelled,
}

/// Outcome of awaiting Owner confirmation for `ApprovalRequired` or `OutOfBoundsDirPrompt`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ApprovalWaitOutcome {
    /// Approve a standard `"ask"` tool prompt (`approval.respond` = `"allow"`).
    Approved,
    /// Decline a standard `"ask"` or OOB directory prompt (`approval.respond` = `"deny"`).
    Denied,
    /// Approve a single OOB directory invocation without persisting (`"allow_once"`).
    AllowOnce,
    /// Approve OOB directory access and persist root to `permissions.json` (`"allow_and_add"`).
    AllowAndAdd,
    /// Turn was cancelled while awaiting Owner response.
    Cancelled,
}

/// Checks non-blockingly whether a [`SessionCommand::Cancel`] has arrived.
pub fn poll_cancelled(cmd_rx: &mut mpsc::Receiver<SessionCommand>) -> bool {
    while let Ok(cmd) = cmd_rx.try_recv() {
        if matches!(cmd, SessionCommand::Cancel) {
            return true;
        }
    }
    false
}

/// Suspends the current turn until a [`SessionCommand::AskResponse`] matching
/// `expected_request_id` arrives, or [`SessionCommand::Cancel`] terminates waiting.
pub async fn wait_for_ask_response(
    cmd_rx: &mut mpsc::Receiver<SessionCommand>,
    expected_request_id: &str,
) -> AskWaitOutcome {
    while let Some(cmd) = cmd_rx.recv().await {
        match cmd {
            SessionCommand::Cancel => return AskWaitOutcome::Cancelled,
            SessionCommand::AskResponse { request_id, answer }
                if request_id == expected_request_id =>
            {
                return AskWaitOutcome::Answered(answer);
            }
            // Ignore stale or unrelated commands while waiting on this `ask_question`.
            _ => {}
        }
    }
    AskWaitOutcome::Cancelled
}

/// Suspends the current turn until an approval decision matching `expected_request_id`
/// arrives, or [`SessionCommand::Cancel`] terminates waiting.
pub async fn wait_for_approval_response(
    cmd_rx: &mut mpsc::Receiver<SessionCommand>,
    expected_request_id: &str,
) -> ApprovalWaitOutcome {
    while let Some(cmd) = cmd_rx.recv().await {
        match cmd {
            SessionCommand::Cancel => return ApprovalWaitOutcome::Cancelled,
            SessionCommand::Approve { request_id } if request_id == expected_request_id => {
                return ApprovalWaitOutcome::Approved;
            }
            SessionCommand::Deny { request_id } if request_id == expected_request_id => {
                return ApprovalWaitOutcome::Denied;
            }
            SessionCommand::AllowDirectoryOnce { request_id }
                if request_id == expected_request_id =>
            {
                return ApprovalWaitOutcome::AllowOnce;
            }
            SessionCommand::AllowAndAddDirectory { request_id }
                if request_id == expected_request_id =>
            {
                return ApprovalWaitOutcome::AllowAndAdd;
            }
            // Ignore mismatched or stale commands while awaiting this prompt.
            _ => {}
        }
    }
    ApprovalWaitOutcome::Cancelled
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn wait_for_ask_response_ignores_mismatched_ids_and_resolves_match() {
        let (tx, mut rx) = mpsc::channel(8);
        tx.send(SessionCommand::AskResponse {
            request_id: "ask_other".into(),
            answer: "Wrong".into(),
        })
        .await
        .unwrap();
        tx.send(SessionCommand::AskResponse {
            request_id: "ask_target".into(),
            answer: "Right".into(),
        })
        .await
        .unwrap();

        let outcome = wait_for_ask_response(&mut rx, "ask_target").await;
        assert_eq!(outcome, AskWaitOutcome::Answered("Right".into()));
    }

    #[tokio::test]
    async fn wait_for_ask_response_returns_cancelled_on_cancel_command() {
        let (tx, mut rx) = mpsc::channel(4);
        tx.send(SessionCommand::Cancel).await.unwrap();
        assert_eq!(
            wait_for_ask_response(&mut rx, "ask_target").await,
            AskWaitOutcome::Cancelled
        );
    }

    #[tokio::test]
    async fn wait_for_approval_response_handles_all_decisions_and_ignores_stale_ids() {
        let (tx, mut rx) = mpsc::channel(8);
        tx.send(SessionCommand::Approve {
            request_id: "perm_stale".into(),
        })
        .await
        .unwrap();
        tx.send(SessionCommand::AllowAndAddDirectory {
            request_id: "perm_target".into(),
        })
        .await
        .unwrap();

        assert_eq!(
            wait_for_approval_response(&mut rx, "perm_target").await,
            ApprovalWaitOutcome::AllowAndAdd
        );
    }
}
