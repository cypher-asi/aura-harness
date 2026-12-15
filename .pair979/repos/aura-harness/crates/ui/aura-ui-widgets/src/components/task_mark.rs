//! The mark at the head of each to-do and task row, and the word a row's
//! detail says for it: TASKS draws it, and so does an open plan card,
//! so a step looks the same wherever it is listed. Work not started yet
//! is an empty box. Live and ended work shows the shared status dots, as
//! on MEMBERS. Every finished task or to-do gets the filled success dot
//! and reads as done, however it was finished: proved by a report or a
//! landing, or only closed. Dropped work gets a barred circle, and work
//! not started its box, in the icon gray (`design::icon_color`). Those
//! two marks stay glyphs: neither is among the icons.

use super::{StatusDot, StatusIcon};
use crate::design;
use crate::themes::Theme;
use aura_ui::events::{TaskState, TodoState, TodoView};

/// The mark of a dropped task or to-do, as the plans show it.
pub const CANCELLED_MARK: &str = "⊘";

/// The mark of work not started yet.
pub const NOT_STARTED_MARK: &str = "☐";

/// How a task or to-do stands, as its row marks it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum TaskMark {
    /// A shared status dot: working, done, failed, or a failure a newer
    /// task made up for (off)
    Dot(StatusDot),
    /// Not started
    NotStarted,
    /// Dropped
    Cancelled,
}

impl TaskMark {
    /// Every mark, so a front end can resolve their colors once.
    pub const ALL: [Self; 7] = [
        Self::Dot(StatusDot::Ok),
        Self::Dot(StatusDot::Busy),
        Self::Dot(StatusDot::Waiting),
        Self::Dot(StatusDot::Failed),
        Self::Dot(StatusDot::Off),
        Self::NotStarted,
        Self::Cancelled,
    ];

    /// A task's mark. A task holds no proof: one that completed or closed
    /// is done. A failure a newer task made up for (`stale`) is no longer
    /// an error.
    #[must_use]
    pub const fn of_task(state: TaskState, stale: bool) -> Self {
        match state {
            TaskState::Open => Self::NotStarted,
            TaskState::Running => Self::Dot(StatusDot::Busy),
            TaskState::Completed | TaskState::Closed => Self::Dot(StatusDot::Ok),
            TaskState::Failed if stale => Self::Dot(StatusDot::Off),
            TaskState::Failed => Self::Dot(StatusDot::Failed),
            TaskState::Cancelled => Self::Cancelled,
        }
    }

    /// The mark of a to-do in `state`. A finished one gets the success
    /// dot whether it was completed or only closed: every finished row
    /// looks alike.
    #[must_use]
    pub const fn of_state(state: TodoState) -> Self {
        match state {
            TodoState::Pending => Self::NotStarted,
            TodoState::InProgress => Self::Dot(StatusDot::Busy),
            TodoState::Cancelled => Self::Cancelled,
            TodoState::Completed | TodoState::Closed => Self::Dot(StatusDot::Ok),
        }
    }

    /// A to-do's mark ([`Self::of_state`]), whether a proof verified it
    /// ([`TodoView::is_done`]) or not, such as one waiting on the user
    /// that the coordinator closed.
    #[must_use]
    pub const fn of_todo(todo: &TodoView) -> Self {
        Self::of_state(todo.state)
    }

    /// The glyph it draws.
    #[must_use]
    pub const fn glyph(self) -> &'static str {
        match self {
            Self::Dot(dot) => dot.glyph(),
            Self::NotStarted => NOT_STARTED_MARK,
            Self::Cancelled => CANCELLED_MARK,
        }
    }

    /// The icon it draws: its glyph in its color, a dot's own color, the
    /// other marks in the icon gray.
    #[must_use]
    pub fn icon(self, theme: &Theme) -> StatusIcon {
        let color = match self {
            Self::Dot(dot) => dot.color(theme),
            Self::NotStarted | Self::Cancelled => design::icon_color(theme),
        };
        StatusIcon::new(self.glyph(), color)
    }

    /// What the row's detail says of it.
    #[must_use]
    pub const fn word(self) -> &'static str {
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
