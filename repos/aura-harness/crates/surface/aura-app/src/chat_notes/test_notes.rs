//! Notes a test keeps on its own thread, apart from the process's,
//! which other tests running beside it would see. Outside tests no
//! thread keeps notes of its own.

use super::ChatNotes;
use std::sync::Arc;

#[cfg(test)]
thread_local! {
    static KEPT: std::cell::RefCell<Option<Arc<ChatNotes>>> = const { std::cell::RefCell::new(None) };
}

/// The notes kept on this thread, if a test keeps any.
#[cfg(test)]
pub(super) fn current() -> Option<Arc<ChatNotes>> {
    KEPT.with(|kept| kept.borrow().clone())
}

/// The notes kept on this thread: none outside tests.
#[cfg(not(test))]
pub(super) const fn current() -> Option<Arc<ChatNotes>> {
    None
}

/// While the guard lives, keep this thread's notes in `notes`: the
/// chats of a `#[tokio::test]` on its one thread, tasks included.
#[cfg(test)]
#[must_use]
pub(crate) fn keep(notes: ChatNotes) -> Guard {
    let notes = Arc::new(notes);
    KEPT.with(|kept| *kept.borrow_mut() = Some(Arc::clone(&notes)));
    Guard(notes)
}

/// Notes kept on a test's thread until dropped.
#[cfg(test)]
pub(crate) struct Guard(Arc<ChatNotes>);

#[cfg(test)]
impl Guard {
    /// The notes kept.
    pub(crate) fn notes(&self) -> &ChatNotes {
        &self.0
    }
}

#[cfg(test)]
impl Drop for Guard {
    fn drop(&mut self) {
        KEPT.with(|kept| *kept.borrow_mut() = None);
    }
}
