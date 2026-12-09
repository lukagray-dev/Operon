//! Antigravity-style `Working... Ns` live ticker and `Worked for Ns` `work_spans`
//! persistence on visible assistant text.
//!
//! What this file does:
//! - Opens numbered spans (`span_01`, `span_02`, ...) when a thinking or tool phase starts.
//! - Computes elapsed wall-clock milliseconds for live `SessionEvent::WorkSpanTick` pushes.
//! - Closes the active span cleanly when the first visible `TextDelta` arrives, producing
//!   a persisted [`WorkSpan`] + `SessionEvent::WorkSpanClosed`.

use std::time::Instant;

use chrono::Utc;

use crate::context::types::WorkSpan;
use crate::events::SessionEvent;

/// Tracks active and completed work spans within a single assistant turn.
#[derive(Debug, Default)]
pub struct WorkSpanTracker {
    next_seq: usize,
    active: Option<ActiveWorkSpan>,
    completed: Vec<WorkSpan>,
}

#[derive(Debug)]
struct ActiveWorkSpan {
    id: String,
    started_at_iso: String,
    started_instant: Instant,
}

impl WorkSpanTracker {
    /// Creates a new empty tracker for one assistant turn.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Opens a new work span if none is currently open, returning its `span_id`.
    pub fn ensure_open(&mut self) -> String {
        if let Some(ref current) = self.active {
            return current.id.clone();
        }
        self.next_seq += 1;
        let id = format!("span_{:02}", self.next_seq);
        self.active = Some(ActiveWorkSpan {
            id: id.clone(),
            started_at_iso: Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Millis, true),
            started_instant: Instant::now(),
        });
        id
    }

    /// Builds a live `SessionEvent::WorkSpanTick` if a span is currently open.
    #[must_use]
    pub fn current_tick_event(&self) -> Option<SessionEvent> {
        let current = self.active.as_ref()?;
        Some(SessionEvent::WorkSpanTick {
            span_id: current.id.clone(),
            duration_ms: current.started_instant.elapsed().as_millis() as u64,
        })
    }

    /// Closes the currently open span (if any) when visible text starts at `before_content_index`,
    /// recording the [`WorkSpan`] and returning `SessionEvent::WorkSpanClosed`.
    pub fn close_if_open(&mut self, before_content_index: usize) -> Option<SessionEvent> {
        let active = self.active.take()?;
        let duration_ms = (active.started_instant.elapsed().as_millis() as u64).max(1);
        let ended_at = Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Millis, true);
        let span_id = active.id.clone();

        self.completed.push(WorkSpan {
            id: active.id,
            started_at: active.started_at_iso,
            ended_at,
            duration_ms,
            before_content_index,
        });

        Some(SessionEvent::WorkSpanClosed {
            span_id,
            duration_ms,
            before_content_index: Some(before_content_index),
        })
    }

    /// Drains and returns all completed spans accumulated so far without resetting `next_seq`
    /// or closing an active span (used between multi-step tool loop iterations).
    pub fn take_completed_opt(&mut self) -> Option<Vec<WorkSpan>> {
        if self.completed.is_empty() {
            None
        } else {
            Some(std::mem::take(&mut self.completed))
        }
    }

    /// Consumes the tracker and returns all completed spans (or `None` if empty).
    #[must_use]
    pub fn into_completed_opt(self) -> Option<Vec<WorkSpan>> {
        if self.completed.is_empty() {
            None
        } else {
            Some(self.completed)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn opens_ticks_and_closes_work_span_cleanly() {
        let mut tracker = WorkSpanTracker::new();
        let id = tracker.ensure_open();
        assert_eq!(id, "span_01");
        assert!(matches!(
            tracker.current_tick_event(),
            Some(SessionEvent::WorkSpanTick { .. })
        ));
        let closed = tracker.close_if_open(1);
        assert!(matches!(
            closed,
            Some(SessionEvent::WorkSpanClosed {
                before_content_index: Some(1),
                ..
            })
        ));
        assert!(tracker.current_tick_event().is_none());
        let list = tracker.into_completed_opt().expect("1 span");
        assert_eq!(list.len(), 1);
        assert_eq!(list[0].before_content_index, 1);
    }
}
