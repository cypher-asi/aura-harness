//! The lists docked under the chat whose entries scroll, the to-do
//! drawer's and the queued-messages panel's, as scroll views for a text
//! selection (`drag_scroll`), the way a side panel's lists are.
//!
//! Each list records, as it draws, where its entries' rows went and which
//! row of the whole list each entry starts on ([`DockView`]). A selection
//! started in those rows counts its rows in the whole list, so it stays on
//! its text while the wheel or a drag held past the list's top or bottom
//! scrolls it, and a drag can run across entries.
//!
//! Invariants:
//! - A docked list draws its view, then tracks the selection
//!   ([`App::track_docked_selection`]), then draws the selection over its
//!   rows, all before its band is copied (`App::dock_band`), since the
//!   chat's overlay tracked the other selections before these rows drew.
//! - The to-do drawer's picked view leaves entries out between those it
//!   shows. Its rows only count as list rows once a scroll turns it into
//!   a window, so the first scroll maps the selection onto the whole list
//!   first ([`App::rebase_docked_selection`]).

use super::{App, Pane};
use ratatui::buffer::Buffer;
use ratatui::layout::Rect;

/// A list docked under the chat whose entries scroll.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum DockList {
    /// The to-do drawer
    TodoDrawer,
    /// The queued-messages panel
    Queue,
}

/// What a selection's rows scroll with.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ViewOwner {
    /// A scroll view of the chat, a side or a Record panel
    Panel(Pane),
    /// A docked list's entries
    Dock(DockList),
}

/// Where a docked list drew its entries last frame.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct DockView {
    /// The rows its entries scroll in
    pub(crate) rows: Rect,
    /// For each entry drawn, top to bottom: the screen row it starts on
    /// and its first row in the whole list
    pub(crate) starts: Vec<(u16, usize)>,
}

impl DockView {
    /// The row of the whole list shown on the view's top row.
    #[must_use]
    pub(crate) fn top(&self) -> usize {
        self.list_row(self.rows.y)
    }

    /// The row of the whole list shown on screen row `y`: counted from the
    /// entry drawn last at or above it, else back from the first entry.
    #[must_use]
    pub(crate) fn list_row(&self, y: u16) -> usize {
        match self.starts.iter().rev().find(|(at, _)| *at <= y) {
            Some(&(at, first)) => first + usize::from(y - at),
            None => self.starts.first().map_or(0, |&(at, first)| {
                first.saturating_sub(usize::from(at.saturating_sub(y)))
            }),
        }
    }

    /// Whether the entries drawn follow each other in the list, with none
    /// left out between them.
    #[must_use]
    pub(crate) fn is_contiguous(&self) -> bool {
        self.starts.windows(2).all(|pair| {
            let ((above, first), (below, next)) = (pair[0], pair[1]);
            next.checked_sub(first) == Some(usize::from(below.saturating_sub(above)))
        })
    }
}

/// The views the docked lists drew last frame; `None` for a list not
/// drawn, or for the to-do drawer while its entries all fit.
#[derive(Debug, Default)]
pub(crate) struct DockViews {
    todo_drawer: Option<DockView>,
    queue: Option<DockView>,
}

impl DockViews {
    /// The view `list` drew last frame.
    pub(crate) const fn get(&self, list: DockList) -> Option<&DockView> {
        match list {
            DockList::TodoDrawer => self.todo_drawer.as_ref(),
            DockList::Queue => self.queue.as_ref(),
        }
    }
}

impl App {
    /// Record where `list` drew its entries this frame, `None` when it
    /// drew none that scroll.
    pub(crate) fn set_dock_view(&mut self, list: DockList, view: Option<DockView>) {
        let views = &mut self.select.dock_views;
        match list {
            DockList::TodoDrawer => views.todo_drawer = view,
            DockList::Queue => views.queue = view,
        }
    }

    /// The view `list` drew last frame.
    pub(super) fn dock_view(&self, list: DockList) -> Option<&DockView> {
        self.select.dock_views.get(list)
    }

    /// Fit a selection in `list`'s entries to the frame just drawn into
    /// `buffer`, right after the list recorded its view: what
    /// [`App::track_selection`] does for the other panels.
    pub(crate) fn track_docked_selection(&mut self, list: DockList, buffer: &Buffer) {
        if self.select.scroll_view == Some(ViewOwner::Dock(list)) {
            self.fit_selection(buffer);
        }
    }

    /// Keep a selection that scrolls with `list`, as its entries are
    /// about to; drop any other selection of the docked rows, which would
    /// sit on entries scrolled under it.
    pub(super) fn keep_or_clear_docked_selection(&mut self, list: DockList) {
        let owned = self.select.scroll_view == Some(ViewOwner::Dock(list))
            && self.selection_view_top().is_some();
        if self.select.docked && !owned {
            self.clear_selection();
        }
    }

    /// Before `list`'s entries first scroll out of a view that left some
    /// out between them (the to-do drawer's picked view), map the rows of
    /// a selection in them, which count the rows on screen, onto the rows
    /// of the whole list, so it stays on its text in the windows that
    /// follow. A view with none left out needs nothing.
    pub(super) fn rebase_docked_selection(&mut self, list: DockList) {
        if self.select.scroll_view != Some(ViewOwner::Dock(list)) {
            return;
        }
        let Some(view) = self.dock_view(list).filter(|view| !view.is_contiguous()) else {
            return;
        };
        let (rows, top) = (view.rows, view.top());
        let rebased: Vec<(u16, usize)> = (rows.top()..rows.bottom())
            .map(|y| (y, view.list_row(y)))
            .collect();
        let Some(selection) = self.select.selection.as_mut() else {
            return;
        };
        if selection.bounds() != rows {
            return;
        }
        selection.remap_rows(|row| {
            let y = rows
                .y
                .checked_add(u16::try_from(row.checked_sub(top)?).ok()?)?;
            rebased.iter().find(|(at, _)| *at == y).map(|(_, to)| *to)
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn view(starts: &[(u16, usize)]) -> DockView {
        DockView {
            rows: Rect::new(0, 10, 20, 8),
            starts: starts.to_vec(),
        }
    }

    #[test]
    fn list_rows_count_from_the_entry_drawn_above() {
        // Entries of two rows at list rows 4 and 6, then one at 20.
        let view = view(&[(10, 4), (12, 6), (14, 20)]);
        let rows: Vec<usize> = (10..18).map(|y| view.list_row(y)).collect();
        assert_eq!(rows, [4, 5, 6, 7, 20, 21, 22, 23]);
        assert_eq!(view.top(), 4);
        assert!(!view.is_contiguous());
    }

    #[test]
    fn a_window_of_entries_is_contiguous() {
        let view = view(&[(10, 4), (12, 6), (15, 9)]);
        assert!(view.is_contiguous());
        assert_eq!(view.list_row(16), 10);
        assert_eq!(DockView::default().top(), 0);
    }

    #[test]
    fn rows_above_the_first_entry_count_back_from_it() {
        let view = view(&[(12, 6)]);
        assert_eq!(view.list_row(10), 4);
        assert_eq!(view.top(), 4);
    }
}
