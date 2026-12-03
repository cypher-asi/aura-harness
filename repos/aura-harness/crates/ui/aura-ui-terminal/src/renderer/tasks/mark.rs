//! The mark at the head of each TASKS row, and the word its detail row
//! says for it. Work not started yet is an empty box. Live and ended
//! work shows the shared status dots, as on MEMBERS. Work proved done
//! gets the filled success dot. Work closed without proof gets a green
//! check and reads as done. Dropped work gets a barred circle, and work
//! not started its box, in the icon gray (`design::icon_color`). The
//! marks stay glyphs, as the copied check does: none is among the icons.

use crate::components::{StatusDot, StatusIcon};
use crate::design;
use crate::events::{TaskState, TodoState, TodoView};
use crate::Theme;

/// The mark of a dropped task or to-do, as the plans show it.
pub(super) const CANCELLED_MARK: &str = "⊘";

/// The mark of work the list calls done though it was only closed.
const DONE_MARK: &str = "✓";

/// The mark of work not started yet.
const NOT_STARTED: &str = "☐";

/// How a task or to-do stands, as its row marks it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum TaskMark {
    /// A shared status dot: working, done, failed, or a failure a newer
    /// task made up for (off)
    Dot(StatusDot),
    /// Not started
    NotStarted,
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
            TaskState::Open => Self::NotStarted,
            TaskState::Running => Self::Dot(StatusDot::Busy),
            TaskState::Completed => Self::Dot(StatusDot::Ok),
            TaskState::Failed if stale => Self::Dot(StatusDot::Off),
            TaskState::Failed => Self::Dot(StatusDot::Failed),
            TaskState::Cancelled => Self::Cancelled,
            TaskState::Closed => Self::Closed,
        }
    }

    /// A to-do's mark: the success dot with a verified proof
    /// ([`TodoView::is_done`]). A completed or closed one still reads as
    /// done, with a green check.
    pub(super) fn of_todo(todo: &TodoView) -> Self {
        if todo.is_done() {
            return Self::Dot(StatusDot::Ok);
        }
        match todo.state {
            TodoState::Pending => Self::NotStarted,
            TodoState::InProgress => Self::Dot(StatusDot::Busy),
            TodoState::Cancelled => Self::Cancelled,
            TodoState::Completed | TodoState::Closed => Self::Closed,
        }
    }

    /// The icon it draws.
    pub(super) fn icon(self, theme: &Theme) -> StatusIcon {
        match self {
            Self::Dot(dot) => StatusIcon::new(dot.glyph(), dot.color(theme)),
            Self::NotStarted => StatusIcon::new(NOT_STARTED, design::icon_color(theme)),
            Self::Cancelled => StatusIcon::new(CANCELLED_MARK, design::icon_color(theme)),
            Self::Closed => StatusIcon::new(DONE_MARK, theme.colors.success),
        }
    }

    /// What the row's detail says of it.
    pub(super) const fn word(self) -> &'static str {
        match self {
            Self::Dot(StatusDot::Waiting) | Self::NotStarted => "pending",
            Self::Dot(StatusDot::Busy) => "working",
            Self::Dot(StatusDot::Ok) | Self::Closed => "done",
            Self::Dot(StatusDot::Failed) => "failed",
            Self::Dot(StatusDot::Off) => "closed",
            Self::Cancelled => "cancelled",
        }
    }
}
