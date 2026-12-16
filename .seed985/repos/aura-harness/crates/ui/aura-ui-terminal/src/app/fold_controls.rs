//! The collapsibles on screen this frame, for a front end that animates
//! them opening and closing.
//!
//! The shared components that draw a collapsible record it as they draw:
//! every foldable [`ListHeading`](crate::components::ListHeading) and
//! every item row with the fold chevron a side-panel list draws
//! (`Body::draw_rows`), and the header of each drawer above the chat's
//! input (`list_drawer::Header::draw`). A front end looks up the control
//! a press landed on ([`App::fold_control_at`]), and after the next draw
//! the control with the same [`FoldKey`]: when its [`FoldExtent`] changed,
//! the press opened, closed, expanded or maximized it, and the rows around
//! its [`FoldControl::anchor`] are to move. No list or drawer records
//! anything itself.
//!
//! Invariants:
//! - The controls are this frame's: cleared before the panels draw, as
//!   the list bands are.
//! - A key names one collapsible across frames: the panel or drawer it is
//!   in, what its heading reads, and which of the headings reading that it
//!   is, counted from the top of what is on screen.

use super::App;
use ratatui::layout::{Position, Rect};
use std::hash::{DefaultHasher, Hash, Hasher};

/// How far a collapsible is open.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FoldExtent {
    /// Folded to its header
    Folded,
    /// Open, at its first view
    Open,
    /// Showing more than its first view, as `+N more` leaves a drawer
    Expanded,
    /// As tall as its panel lets it be
    Maximized,
}

impl FoldExtent {
    /// [`Self::Open`] when `open`, else [`Self::Folded`].
    #[must_use]
    pub const fn of(open: bool) -> Self {
        if open {
            Self::Open
        } else {
            Self::Folded
        }
    }
}

/// Which collapsible a control is, the same from one frame to the next.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct FoldKey(u64);

impl FoldKey {
    /// The key of the `nth` collapsible reading `label` in `scope`, the
    /// panel tab or drawer it is drawn in.
    #[must_use]
    pub fn new(scope: impl Hash, label: &str, nth: usize) -> Self {
        let mut hasher = DefaultHasher::new();
        scope.hash(&mut hasher);
        label.hash(&mut hasher);
        nth.hash(&mut hasher);
        Self(hasher.finish())
    }
}

/// A collapsible as drawn this frame.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FoldControl {
    pub key: FoldKey,
    /// The cells a click on which may fold, open or expand it
    pub hit: Rect,
    /// Its header's row, where the rows under it open or close; its
    /// column is inside the panel the collapsible is in
    pub anchor: Position,
    pub extent: FoldExtent,
}

/// A collapsible row of a list: which of its drawn lines, from the list's
/// top, what it reads, and whether it is open.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FoldRow {
    pub line: u16,
    pub label: String,
    pub open: bool,
    /// Lines the row takes from `line`, all of which a click on folds it:
    /// two for an item with a second row
    pub lines: u16,
}

/// This frame's collapsibles.
#[derive(Debug, Default)]
pub(crate) struct FoldControls {
    controls: Vec<FoldControl>,
}

impl App {
    /// The collapsibles drawn in the last frame.
    #[must_use]
    pub fn fold_controls(&self) -> &[FoldControl] {
        &self.panels.fold_controls.controls
    }

    /// The collapsible a click on cell `at` may fold, open or expand.
    #[must_use]
    pub fn fold_control_at(&self, at: Position) -> Option<FoldControl> {
        self.fold_controls()
            .iter()
            .rev()
            .find(|control| control.hit.contains(at))
            .copied()
    }

    /// The collapsible with key `key`, as drawn in the last frame.
    #[must_use]
    pub fn fold_control(&self, key: FoldKey) -> Option<FoldControl> {
        self.fold_controls()
            .iter()
            .find(|control| control.key == key)
            .copied()
    }

    /// Record a collapsible drawn this frame. A control may be recorded
    /// more than once with other hit cells, as a drawer's `Show less` row.
    pub(crate) fn note_fold_control(&mut self, control: FoldControl) {
        self.panels.fold_controls.controls.push(control);
    }

    /// Record the collapsible rows `folds` of a list in `scope` drawn in
    /// `rows`, one grid row a line, each clicked anywhere on its lines.
    pub(crate) fn note_list_folds(
        &mut self,
        scope: impl Hash + Copy,
        rows: Rect,
        folds: &[FoldRow],
    ) {
        for (index, fold) in folds.iter().enumerate() {
            if fold.line >= rows.height {
                break;
            }
            let nth = folds[..index]
                .iter()
                .filter(|other| other.label == fold.label)
                .count();
            let y = rows.y + fold.line;
            self.note_fold_control(FoldControl {
                key: FoldKey::new(scope, &fold.label, nth),
                hit: Rect {
                    y,
                    height: fold.lines.clamp(1, rows.height - fold.line),
                    ..rows
                },
                anchor: Position::new(rows.x, y),
                extent: FoldExtent::of(fold.open),
            });
        }
    }

    /// Forget last frame's collapsibles, before the panels draw.
    pub(crate) fn clear_fold_controls(&mut self) {
        self.panels.fold_controls.controls.clear();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row(line: u16, label: &str, open: bool) -> FoldRow {
        FoldRow {
            line,
            label: label.to_owned(),
            open,
            lines: 1,
        }
    }

    #[test]
    fn a_lists_folds_are_found_where_they_are_drawn_and_keep_their_keys() {
        let mut app = App::new();
        let rows = Rect::new(2, 5, 30, 4);
        let folds = [
            row(0, "ACTIVE", true),
            row(1, "TODAY", false),
            row(2, "TODAY", true),
            row(9, "OFF SCREEN", true),
        ];
        app.note_list_folds("members", rows, &folds);
        assert_eq!(app.fold_controls().len(), 3, "only the rows on screen");
        let today = app.fold_control_at(Position::new(20, 6)).expect("TODAY");
        assert_eq!(today.anchor, Position::new(2, 6));
        assert_eq!(today.extent, FoldExtent::Folded);
        assert_eq!(today.hit, Rect::new(2, 6, 30, 1));
        let second = app
            .fold_control_at(Position::new(2, 7))
            .expect("TODAY again");
        assert_ne!(today.key, second.key, "a repeated label is its own control");
        assert!(
            app.fold_control_at(Position::new(1, 6)).is_none(),
            "left of the rows"
        );
        assert!(
            app.fold_control_at(Position::new(2, 8)).is_none(),
            "no fold there"
        );

        // Next frame, TODAY moved down a row and opened.
        app.clear_fold_controls();
        assert!(app.fold_controls().is_empty());
        let moved = [row(0, "ACTIVE", true), row(2, "TODAY", true)];
        app.note_list_folds("members", rows, &moved);
        let now = app.fold_control(today.key).expect("the same TODAY");
        assert_eq!(now.anchor.y, 7);
        assert_eq!(now.extent, FoldExtent::Open);
    }

    #[test]
    fn keys_tell_panels_labels_and_repeats_apart() {
        let key = FoldKey::new("members", "ACTIVE", 0);
        assert_eq!(key, FoldKey::new("members", "ACTIVE", 0));
        assert_ne!(key, FoldKey::new("info", "ACTIVE", 0));
        assert_ne!(key, FoldKey::new("members", "ARCHIVED", 0));
        assert_ne!(key, FoldKey::new("members", "ACTIVE", 1));
    }

    #[test]
    fn an_open_flag_is_an_extent() {
        assert_eq!(FoldExtent::of(true), FoldExtent::Open);
        assert_eq!(FoldExtent::of(false), FoldExtent::Folded);
    }
}
