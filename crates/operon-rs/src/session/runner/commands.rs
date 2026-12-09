//! Inbound `SessionCommand` inspection, cooperative cancellation, and interactive
//! `ask_question` suspension helpers.
//!
//! What this file does:
//! - Polls `mpsc::Receiver<SessionCommand>` non-blockingly for `Cancel`.
//! - Suspends execution via `wait_for_ask_response` until a matching
//!   `SessionCommand::AskResponse` arrives or the user cancels.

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
}
