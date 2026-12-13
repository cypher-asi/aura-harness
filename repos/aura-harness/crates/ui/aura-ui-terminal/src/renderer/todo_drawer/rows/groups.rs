//! Group before paging, count before fitting. A wait overrides a stale
//! in-progress flag. Merges are separate queue work, not active tasks.
use crate::events::{TodoState, TodoView};

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(super) enum Group {
    Active,
    Waiting,
    Blocked,
    Ready,
}

impl Group {
    pub(super) fn of(todo: &TodoView) -> Self {
        if todo.waits_on_user() {
            Self::Waiting
        } else if todo.blocked_by.is_some() {
            Self::Blocked
        } else if todo.state == TodoState::InProgress {
            Self::Active
        } else {
            Self::Ready
        }
    }

    fn label(self) -> &'static str {
        match self {
            Self::Active => "Active",
            Self::Waiting => "Waiting on you",
            Self::Blocked => "Blocked",
            Self::Ready => "Ready",
        }
    }
}

#[derive(Default)]
pub(in crate::renderer::todo_drawer) struct Groups {
    counts: [usize; 4],
    previous: Option<Group>,
}

impl Groups {
    pub(in crate::renderer::todo_drawer) fn new(todos: &[TodoView]) -> Self {
        let mut groups = Self::default();
        for todo in todos.iter().filter(|t| !t.state.is_closed()) {
            groups.counts[Group::of(todo) as usize] += 1;
        }
        groups
    }

    pub(super) fn summary(&self) -> String {
        use std::fmt::Write;
        let mut text = format!("{} active", self.active());
        for group in [Group::Waiting, Group::Blocked, Group::Ready] {
            let count = self.counts[group as usize];
            if count > 0 {
                let _ = write!(text, " · {count} {}", group.label().to_lowercase());
            }
        }
        text
    }

    pub(super) fn active(&self) -> usize {
        self.counts[Group::Active as usize]
    }

    // Keep the first visible item's detail as the group heading even
    // when the viewport starts partway through a group. No dead hit rows.
    pub(super) fn heading(&mut self, todo: &TodoView) -> Option<String> {
        if todo.state.is_closed() {
            return None;
        }
        let group = Group::of(todo);
        if self.previous.replace(group) == Some(group) {
            return None;
        }
        Some(format!(
            "{} ({})",
            group.label(),
            self.counts[group as usize]
        ))
    }
}
