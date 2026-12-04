//! What an open todo waits on before anyone can start it: the user
//! ([`TodoItem::needs_user`]), another item that is still open
//! ([`TodoItem::after`]), or an item in progress that changes some of
//! its paths ([`TodoItem::paths`]).

use super::{TodoItem, TodoStatus};

impl TodoItem {
    /// Whether it is open and waits on the user ([`Self::needs_user`]).
    #[must_use]
    pub fn waits_on_user(&self) -> bool {
        self.status.is_open() && self.needs_user.is_some()
    }
}

/// The item of `todos` that `item` comes after ([`TodoItem::after`]),
/// while that one is open. A missing or closed one holds nothing.
#[must_use]
pub fn waits_for<'a>(todos: &'a [TodoItem], item: &TodoItem) -> Option<&'a TodoItem> {
    let after = item.after.as_deref()?;
    todos
        .iter()
        .find(|other| other.id == after && other.id != item.id && other.status.is_open())
}

/// The item of `todos` in progress that changes some of the paths of
/// `item`, one not started yet: two agents on the same files make merges
/// that conflict. An item in progress already holds nothing back.
#[must_use]
pub fn sharing_paths<'a>(todos: &'a [TodoItem], item: &TodoItem) -> Option<&'a TodoItem> {
    if item.status != TodoStatus::Pending || item.paths.is_empty() {
        return None;
    }
    todos.iter().find(|other| {
        other.id != item.id
            && other.status == TodoStatus::InProgress
            && other
                .paths
                .iter()
                .any(|theirs| item.paths.iter().any(|ours| paths_overlap(ours, theirs)))
    })
}

/// Whether the paths `a` and `b` name some of the same files: one is the
/// other, or a folder holding it. A glob stands for the folder before its
/// first wildcard, so `crates/server/**` and `crates/server/src/*.rs`
/// both stand for `crates/server`, and `*.md` for the whole project.
#[must_use]
pub fn paths_overlap(a: &str, b: &str) -> bool {
    let (a, b) = (folder_of(a), folder_of(b));
    let within = |inner: &str, outer: &str| {
        outer.is_empty()
            || inner == outer
            || inner
                .strip_prefix(outer)
                .is_some_and(|rest| rest.starts_with('/'))
    };
    within(&a, &b) || within(&b, &a)
}

/// `path` without `./`, a trailing `/`, and from its first wildcard on.
fn folder_of(path: &str) -> String {
    let path = path.trim().trim_start_matches("./");
    let plain = match path.find(['*', '?', '[', '{']) {
        Some(wild) => path[..wild]
            .rsplit_once('/')
            .map_or("", |(folder, _)| folder),
        None => path,
    };
    plain.trim_end_matches('/').to_string()
}

/// The open items of `todos` that can be started now: waiting neither on
/// the user, nor on another open item, nor on one in progress that
/// changes some of their paths.
pub fn startable(todos: &[TodoItem]) -> impl Iterator<Item = &TodoItem> {
    todos.iter().filter(|item| {
        item.status.is_open()
            && item.needs_user.is_none()
            && waits_for(todos, item).is_none()
            && sharing_paths(todos, item).is_none()
    })
}
