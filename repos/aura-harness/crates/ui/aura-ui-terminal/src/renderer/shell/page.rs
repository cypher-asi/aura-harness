//! A page of Profile or Settings as list rows: its headings, facts,
//! settings and commands built into the design system's shared rows, so
//! the page reads as every other list does.
//!
//! ```text
//!     WHEN A LONG TURN ENDS                 a heading
//!  ●  Terminal bell  on                     a setting that is on
//!     Alert after  10 s                     a setting
//!     Sign out                              a command
//! ```
//!
//! - A heading is the shared [`ListHeading`]: one row, in capitals in the
//!   heading gray, its label at `NAME_COLUMN`, with no blank row.
//! - Every other row is a [`ListItem`]: its label as the item's name, its
//!   value as the item's muted detail after it. A command (sign in or
//!   out, the account's details) is an item like any other, its whole row
//!   taking the click, as a channel's row in CHANNELS does.
//! - A value's tone shows in the icon column as the shared
//!   [`StatusDot`]: the accent dot for a value that is on or needs
//!   attention, the error dot for a failure; other rows leave it blank.
//! - A row that can be worked is selected while picked on a focused page
//!   and hovered under the pointer; a fact never lights.

use crate::app::shell::{PageRow, RowKind};
use crate::components::{CellState, ListHeading, StatusDot, StatusIcon, Value};
use crate::view::{ListItem, ListRow};
use crate::Theme;

/// How the page is drawn: the picked row, the hovered one, the theme.
pub(super) struct Look<'t> {
    pub(super) picked: Option<usize>,
    pub(super) hovered: Option<usize>,
    pub(super) theme: &'t Theme,
}

/// The dot a value in `tone` shows in its row's icon column, if any.
const fn tone_dot(tone: Value) -> Option<StatusDot> {
    match tone {
        Value::Flag => Some(StatusDot::Ok),
        Value::Error => Some(StatusDot::Failed),
        Value::Plain | Value::Quiet => None,
    }
}

/// Row `index` of the page, `row`, as a list row.
fn list_row(row: &PageRow, index: usize, look: &Look<'_>) -> ListRow {
    if row.kind == RowKind::Gap {
        return ListRow::Blank;
    }
    if row.kind == RowKind::Heading {
        return ListRow::Heading(ListHeading::plain(row.label.as_str()));
    }
    let workable = row.action().is_some();
    let state = CellState::of(
        workable && look.picked == Some(index),
        workable && look.hovered == Some(index),
    );
    let colors = &look.theme.colors;
    let icon = tone_dot(row.tone).map_or_else(
        || StatusIcon::new("", colors.muted),
        |dot| StatusIcon::new(dot.glyph(), dot.color(look.theme)),
    );
    ListRow::Item(ListItem {
        detail: (!row.value.is_empty()).then(|| row.value.clone()),
        ..ListItem::new(state, icon, row.label.as_str())
    })
}

/// The page's `rows` as list rows, one line each, in their order.
pub(super) fn list_rows(rows: &[PageRow], look: &Look<'_>) -> Vec<ListRow> {
    rows.iter()
        .enumerate()
        .map(|(index, row)| list_row(row, index, look))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::shell::RowAction;
    use crate::design::NAME_COLUMN;

    fn look(theme: &Theme, picked: Option<usize>, hovered: Option<usize>) -> Look<'_> {
        Look {
            picked,
            hovered,
            theme,
        }
    }

    fn item(row: &ListRow) -> &ListItem {
        row.item().expect("an item")
    }

    #[test]
    fn a_heading_is_a_plain_list_heading_of_one_row() {
        let theme = Theme::cyber();
        let rows = list_rows(&[PageRow::heading("Theme")], &look(&theme, None, None));
        let ListRow::Heading(heading) = &rows[0] else {
            panic!("not a heading: {:?}", rows[0]);
        };
        assert_eq!(heading, &ListHeading::plain("Theme"));
        assert_eq!(heading.height(), 1);
    }

    #[test]
    fn a_fact_is_an_item_named_by_its_label_with_its_value_as_detail() {
        let theme = Theme::cyber();
        let rows = list_rows(
            &[PageRow::info("Name", "Ada"), PageRow::info("Empty", "")],
            &look(&theme, None, None),
        );
        let fact = item(&rows[0]);
        assert_eq!(fact.name, "Name");
        assert_eq!(fact.detail.as_deref(), Some("Ada"));
        assert_eq!(
            (fact.second.as_ref(), fact.state),
            (None, CellState::Normal)
        );
        assert_eq!(item(&rows[1]).detail, None);
        let line: String = rows[0]
            .line(30, &theme)
            .spans
            .iter()
            .map(|span| span.content.as_ref())
            .collect();
        assert_eq!(line.find("Name"), Some(NAME_COLUMN), "{line:?}");
    }

    #[test]
    fn only_rows_that_can_be_worked_light() {
        let theme = Theme::cyber();
        let rows = [
            PageRow::control("Bell", "on", RowAction::Bell),
            PageRow::info("API", "active"),
            PageRow::control("Alert after", "10 s", RowAction::NotifyAfter),
        ];
        let picked = list_rows(&rows, &look(&theme, Some(0), Some(2)));
        assert_eq!(item(&picked[0]).state, CellState::Selected);
        assert_eq!(item(&picked[2]).state, CellState::Hovered);
        let fact = list_rows(&rows, &look(&theme, Some(1), Some(1)));
        assert_eq!(item(&fact[1]).state, CellState::Normal);
    }

    #[test]
    fn a_tone_shows_as_the_shared_status_dot() {
        let theme = Theme::cyber();
        let rows = [
            PageRow::info("ZID", "signed in").tone(Value::Flag),
            PageRow::info("Database sync", "down").tone(Value::Error),
            PageRow::info("Route", "x").tone(Value::Quiet),
        ];
        let rows = list_rows(&rows, &look(&theme, None, None));
        let ok = StatusDot::Ok;
        let failed = StatusDot::Failed;
        assert_eq!(
            item(&rows[0]).icon,
            StatusIcon::new(ok.glyph(), ok.color(&theme))
        );
        assert_eq!(
            item(&rows[1]).icon,
            StatusIcon::new(failed.glyph(), failed.color(&theme))
        );
        assert_eq!(item(&rows[2]).icon, StatusIcon::new("", theme.colors.muted));
    }

    #[test]
    fn a_command_is_a_plain_item_whose_row_lights_whole() {
        let theme = Theme::cyber();
        let rows = [PageRow::control("Sign out", "", RowAction::SignOut)];
        let rows = list_rows(&rows, &look(&theme, None, Some(0)));
        let command = item(&rows[0]);
        assert_eq!(command.name, "Sign out");
        assert_eq!(command.state, CellState::Hovered);
        let line = rows[0].line(30, &theme);
        assert!(line
            .spans
            .iter()
            .all(|span| span.style.bg == Some(theme.colors.surface_hover)));
    }
}
