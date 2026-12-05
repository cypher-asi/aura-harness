//! The mark at the head of each TASKS row, and the word its detail row
//! says for it. Work not started yet is an empty box. Live and ended
//! work shows the shared status dots, as on MEMBERS. Every finished task
//! or to-do gets the filled success dot and reads as done, however it
//! was finished: proved by a report or a landing, or only closed. Dropped
//! work gets a barred circle, and work not started its box, in the icon
//! gray (`design::icon_color`). Those two marks stay glyphs: neither is
//! among the icons.

use crate::components::{StatusDot, StatusIcon};
use crate::design;
use crate::events::{TaskState, TodoState, TodoView};
use crate::Theme;

/// The mark of a dropped task or to-do, as the plans show it.
pub(super) const CANCELLED_MARK: &str = "⊘";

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
}

impl TaskMark {
    /// A task's mark. A task holds no proof: one that completed or closed
    /// is done. A failure a newer task made up for (`stale`) is no longer
    /// an error.
    pub(super) const fn of_task(state: TaskState, stale: bool) -> Self {
        match state {
            TaskState::Open => Self::NotStarted,
            TaskState::Running => Self::Dot(StatusDot::Busy),
            TaskState::Completed | TaskState::Closed => Self::Dot(StatusDot::Ok),
            TaskState::Failed if stale => Self::Dot(StatusDot::Off),
            TaskState::Failed => Self::Dot(StatusDot::Failed),
            TaskState::Cancelled => Self::Cancelled,
        }
    }

    /// A to-do's mark. A finished one gets the success dot whether a proof
    /// verified it ([`TodoView::is_done`]) or it was only completed or
    /// closed, such as one waiting on the user that the coordinator
    /// closed: every finished row looks alike.
    pub(super) const fn of_todo(todo: &TodoView) -> Self {
        match todo.state {
            TodoState::Pending => Self::NotStarted,
            TodoState::InProgress => Self::Dot(StatusDot::Busy),
            TodoState::Cancelled => Self::Cancelled,
            TodoState::Completed | TodoState::Closed => Self::Dot(StatusDot::Ok),
        }
    }

    /// The icon it draws.
    pub(super) fn icon(self, theme: &Theme) -> StatusIcon {
        match self {
            Self::Dot(dot) => StatusIcon::new(dot.glyph(), dot.color(theme)),
            Self::NotStarted => StatusIcon::new(NOT_STARTED, design::icon_color(theme)),
            Self::Cancelled => StatusIcon::new(CANCELLED_MARK, design::icon_color(theme)),
        }
    }

    /// What the row's detail says of it.
    pub(super) const fn word(self) -> &'static str {
        match self {
            Self::Dot(StatusDot::Waiting) | Self::NotStarted => "pending",
            Self::Dot(StatusDot::Busy) => "working",
            Self::Dot(StatusDot::Ok) => "done",
            Self::Dot(StatusDot::Failed) => "failed",
            Self::Dot(StatusDot::Off) => "closed",
            Self::Cancelled => "cancelled",
        }
    }
}
