//! Deterministic `LifecycleState` machine (`Idle`, `Running`, `Paused`, `Done`, `Failed`).
//!
//! How it connects:
//! - Tracked inside `session::runner::loop_impl` to prevent invalid state transitions
//!   (such as completing a cancelled turn or double-starting a turn).

use serde::{Deserialize, Serialize};

/// Execution lifecycle state for a single `SessionRunner` turn.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LifecycleState {
    /// No active turn is executing for this session.
    #[default]
    Idle,
    /// Actively streaming LLM output or compacting context.
    Running,
    /// Suspended awaiting user input (`AskQuestion`, `ApprovalRequired`, or `OutOfBoundsDirPrompt`).
    Paused,
    /// Turn finished cleanly (`TurnComplete` + `Done`).
    Done,
    /// Turn terminated due to cancellation or upstream/runtime error.
    Failed,
}

impl LifecycleState {
    /// Returns `true` if the turn is currently active (`Running` or `Paused`).
    #[must_use]
    pub const fn is_active(self) -> bool {
        matches!(self, Self::Running | Self::Paused)
    }

    /// Attempts to transition from `self` to `next`, returning `false` on invalid jumps.
    pub fn transition_to(&mut self, next: Self) -> bool {
        let valid = matches!(
            (*self, next),
            (Self::Idle, Self::Running)
                | (Self::Running, Self::Paused | Self::Done | Self::Failed)
                | (Self::Paused, Self::Running | Self::Failed | Self::Done)
                | (Self::Done | Self::Failed, Self::Running | Self::Idle)
        );
        if valid {
            *self = next;
        }
        valid
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lifecycle_transitions_enforce_valid_flow() {
        let mut state = LifecycleState::Idle;
        assert!(!state.transition_to(LifecycleState::Done));
        assert!(state.transition_to(LifecycleState::Running));
        assert!(state.is_active());
        assert!(state.transition_to(LifecycleState::Paused));
        assert!(state.transition_to(LifecycleState::Running));
        assert!(state.transition_to(LifecycleState::Done));
        assert!(!state.is_active());
    }
}
