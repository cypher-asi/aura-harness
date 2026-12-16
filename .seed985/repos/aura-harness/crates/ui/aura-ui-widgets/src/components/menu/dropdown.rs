//! A dropdown: the menu a button opens to pick one of a few choices,
//! such as the footer's approval level. It is the standard menu
//! ([`super::render_menu`]) with one row a choice, the current choice
//! marked `current` beside its label and highlighted, so Enter keeps it.
//! The menu opens from the button's first cell ([`Dropdown::anchor`]):
//! below it, or above it when there is no room below, as in the footer
//! ([`super::place_menu`]).
//!
//! What a pick does stays the caller's: [`Dropdown::pick`] says which
//! choice to switch to, and nothing for the current one, which only
//! closes the menu.
//!
//! ```text
//!  ┌───────────────┐
//!  │ YOLO  current │
//!  │ ASK           │
//!  │ STRICT        │
//!  └───────────────┘
//!  YOLO · Opus 5.5
//! ```

use super::MenuRow;
use ratatui::layout::{Position, Rect};

/// What the current choice says beside its label.
pub const CURRENT: &str = "  current";

/// The choices of a dropdown, by label, and which one is current.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Dropdown {
    /// Each choice's label, in order
    labels: Vec<String>,
    /// The index of the current choice, when one of them is
    current: Option<usize>,
}

impl Dropdown {
    /// A dropdown of `labels`, the one at `current` marked. A `current`
    /// past the end marks none.
    #[must_use]
    pub fn new(labels: Vec<String>, current: Option<usize>) -> Self {
        let current = current.filter(|&index| index < labels.len());
        Self { labels, current }
    }

    /// A dropdown of `choices`, each read by `label`, the one equal to
    /// `current` marked.
    #[must_use]
    pub fn of<T: PartialEq>(
        choices: &[T],
        current: Option<&T>,
        label: impl Fn(&T) -> String,
    ) -> Self {
        let labels = choices.iter().map(label).collect();
        let current = current.and_then(|current| choices.iter().position(|c| c == current));
        Self::new(labels, current)
    }

    /// How many choices it has.
    #[must_use]
    pub fn len(&self) -> usize {
        self.labels.len()
    }

    /// Whether it has no choices.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.labels.is_empty()
    }

    /// The index of the current choice, when one is.
    #[must_use]
    pub const fn current(&self) -> Option<usize> {
        self.current
    }

    /// The menu's rows: each choice's label, the current one with
    /// [`CURRENT`] beside it.
    #[must_use]
    pub fn rows(&self) -> Vec<MenuRow> {
        self.labels
            .iter()
            .enumerate()
            .map(|(index, label)| {
                let detail = if Some(index) == self.current {
                    CURRENT
                } else {
                    ""
                };
                MenuRow::with_detail(label.clone(), detail)
            })
            .collect()
    }

    /// The row lit when the menu opens: the current choice, else the
    /// first.
    #[must_use]
    pub fn highlighted(&self) -> usize {
        self.current.unwrap_or(0)
    }

    /// The choice to switch to when row `index` is picked: `None` for the
    /// current choice, which only closes the menu, and for a row it does
    /// not have.
    #[must_use]
    pub fn pick(&self, index: usize) -> Option<usize> {
        (index < self.labels.len() && Some(index) != self.current).then_some(index)
    }

    /// The cell a dropdown opened on `button` opens from: its first.
    #[must_use]
    pub const fn anchor(button: Rect) -> Position {
        Position::new(button.x, button.y)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn levels(current: Option<usize>) -> Dropdown {
        let labels = ["YOLO", "ASK", "STRICT"].map(String::from).to_vec();
        Dropdown::new(labels, current)
    }

    fn details(dropdown: &Dropdown) -> Vec<String> {
        dropdown.rows().into_iter().map(|row| row.detail).collect()
    }

    #[test]
    fn the_current_choice_is_marked_and_highlighted() {
        let dropdown = levels(Some(1));
        let labels: Vec<String> = dropdown.rows().into_iter().map(|row| row.label).collect();
        assert_eq!(labels, ["YOLO", "ASK", "STRICT"]);
        assert_eq!(details(&dropdown), ["", CURRENT, ""]);
        assert_eq!(dropdown.highlighted(), 1);
        assert!(dropdown.rows().iter().all(|row| !row.opens_submenu));
    }

    #[test]
    fn with_no_current_choice_none_is_marked_and_the_first_is_lit() {
        for current in [None, Some(3), Some(usize::MAX)] {
            let dropdown = levels(current);
            assert_eq!(dropdown.current(), None, "{current:?}");
            assert_eq!(details(&dropdown), ["", "", ""], "{current:?}");
            assert_eq!(dropdown.highlighted(), 0, "{current:?}");
        }
    }

    #[test]
    fn a_pick_switches_to_another_choice_only() {
        let dropdown = levels(Some(0));
        let cases = [(0, None), (1, Some(1)), (2, Some(2)), (3, None), (99, None)];
        for (index, want) in cases {
            assert_eq!(dropdown.pick(index), want, "{index}");
        }
        let unmarked = levels(None);
        assert_eq!(
            unmarked.pick(0),
            Some(0),
            "nothing current: every row picks"
        );
    }

    #[test]
    fn of_reads_typed_choices_and_finds_the_current_one() {
        #[derive(Debug, Clone, Copy, PartialEq)]
        enum Level {
            Low,
            High,
        }
        let choices = [Level::Low, Level::High];
        let label = |level: &Level| format!("{level:?}").to_uppercase();
        let dropdown = Dropdown::of(&choices, Some(&Level::High), label);
        assert_eq!(dropdown.len(), 2);
        assert_eq!(dropdown.current(), Some(1));
        assert_eq!(dropdown.rows()[0].label, "LOW");
        assert_eq!(Dropdown::of(&choices, None, label).current(), None);
        assert!(Dropdown::of(&[] as &[Level], None, label).is_empty());
    }

    #[test]
    fn it_opens_from_the_buttons_first_cell() {
        let button = Rect::new(4, 29, 6, 1);
        assert_eq!(Dropdown::anchor(button), Position::new(4, 29));
    }
}
