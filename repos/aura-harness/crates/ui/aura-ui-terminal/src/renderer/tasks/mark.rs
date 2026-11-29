//! The mark at the head of each TASKS row, and the word its detail row
//! says for it. Live and ended work shows the shared status dots, as on
//! MEMBERS. Only work proved done gets the filled success dot. Work
//! closed without proof gets a muted dash, and dropped work a muted
//! barred circle, so neither reads as done.

use super::CLOSED_MARK;
use crate::components::{StatusDot, StatusIcon};
use crate::events::{TaskState, TodoState, TodoView};
use crate::Theme;

/// The mark of a dropped task or to-do, as the plans show it.
pub(super) const CANCELLED_MARK: &str = "⊘";

/// How a task or to-do stands, as its row marks it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum TaskMark {
    /// A shared status dot: pending, working, done, failed, or a
    /// failure a newer task made up for (off)
    Dot(StatusDot),
    /// Dropped
    Cancelled,
    /// Settled with nothing to prove it done
    Closed,
}

impl TaskMark {
    /// A task's mark. A task holds no proof: one that completed is done.
    /// A failure a newer task made up for (`stale`) is no longer an error.
    pub(super) const fn of_task(state: TaskState, stale: bool) -> Self {
        match state {
            TaskState::Open => Self::Dot(StatusDot::Waiting),
            TaskState::Running => Self::Dot(StatusDot::Busy),
            TaskState::Completed => Self::Dot(StatusDot::Ok),
            TaskState::Failed if stale => Self::Dot(StatusDot::Off),
            TaskState::Failed => Self::Dot(StatusDot::Failed),
            TaskState::Cancelled => Self::Cancelled,
            TaskState::Closed => Self::Closed,
        }
    }

    /// A to-do's mark: done only with a verified proof
    /// ([`TodoView::is_done`]), else a completed one is only closed.
    pub(super) fn of_todo(todo: &TodoView) -> Self {
        if todo.is_done() {
            return Self::Dot(StatusDot::Ok);
        }
        match todo.state {
            TodoState::Pending => Self::Dot(StatusDot::Waiting),
            TodoState::InProgress => Self::Dot(StatusDot::Busy),
            TodoState::Cancelled => Self::Cancelled,
            TodoState::Completed | TodoState::Closed => Self::Closed,
        }
    }

    /// The icon it draws.
    pub(super) fn icon(self, theme: &Theme) -> StatusIcon {
        match self {
            Self::Dot(dot) => StatusIcon::new(dot.glyph(), dot.color(theme)),
            Self::Cancelled => StatusIcon::new(CANCELLED_MARK, theme.colors.muted),
            Self::Closed => StatusIcon::new(CLOSED_MARK, theme.colors.muted),
        }
    }

    /// What the row's detail says of it.
    pub(super) const fn word(self) -> &'static str {
        match self {
            Self::Dot(StatusDot::Waiting) => "pending",
            Self::Dot(StatusDot::Busy) => "working",
            Self::Dot(StatusDot::Ok) => "done",
            Self::Dot(StatusDot::Failed) => "failed",
            Self::Dot(StatusDot::Off) | Self::Closed => "closed",
            Self::Cancelled => "cancelled",
        }
    }
}
