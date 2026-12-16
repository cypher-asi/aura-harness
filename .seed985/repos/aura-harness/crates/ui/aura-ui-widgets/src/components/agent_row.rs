//! The right end of an agent's row in the projects list and roster: its
//! buttons, time and code cells, shared by the renderer that draws them
//! and the hit-testing that finds the buttons.

use super::button::{Button, ButtonContent};
use super::list_row::TIME_COLUMNS;
use crate::animation::AURA_WIDTH;
use crate::design::{link_style, ButtonSize};
use aura_ui::icon::Icon;
use ratatui::{style::Style, text::Span};
use std::ops::Range;
use unicode_width::UnicodeWidthStr;

/// Columns of a cloud agent's cloud column: a blank, then its cloud and
/// what follows it (`☁ !`, the blank the desktop's cloud icon spans and
/// the `!` of a node that couldn't be updated).
pub const CLOUD_COLUMNS: usize = 4;

/// A button drawn on a hovered agent's row in the projects list. Clicking
/// elsewhere on the row already shows the agent, so there is no button
/// for that.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AgentButton {
    /// Archives the agent.
    Archive,
}

impl AgentButton {
    /// The buttons, left to right as drawn.
    pub const ALL: [Self; 1] = [Self::Archive];

    /// The icon the button shows: the same in a terminal, as its plain
    /// glyph, and where the front end draws icons itself.
    pub const fn icon(self) -> Icon {
        match self {
            Self::Archive => Icon::Archive,
        }
    }

    /// The design system's button it is drawn as: its icon alone, small,
    /// as every button in a row is. Its text is what the row writes and
    /// its width what the hit-testing counts.
    #[must_use]
    pub const fn button(self) -> Button {
        Button::new(ButtonContent::Icon(self.icon()), ButtonSize::Small)
    }
}

/// The fewest columns an agent's name keeps beside its code; narrower rows
/// drop the code instead.
const MIN_NAME_BESIDE_CODE: usize = 4;

/// Columns before the name on the row of an agent at `depth`: one leading
/// space, the spawn guides at `AURA_WIDTH + 2` columns per level, then the
/// icon column and the space after it, as `tree_row` lays them out.
fn agent_row_lead(depth: usize) -> usize {
    1 + depth * (AURA_WIDTH + 2) + AURA_WIDTH + 1
}

/// What a projects-list or roster row shows right of its buttons, flush
/// with the right edge: with a code column, the blanks a short code leaves
/// of it; then a cloud agent's cloud column, the time cell, then the code
/// cell (on roster rows, the definition's abbreviation).
///
/// The cloud column is [`CLOUD_COLUMNS`] wide, on a cloud agent's row
/// only. The time cell is the time with a space on each side (` 5m `).
/// With no time it is a single space, which keeps the last button or the
/// code off the time's place, or nothing on a row with neither buttons nor
/// a code column. Beside a cloud with no code column it is always
/// [`TIME_COLUMNS`] wide, the time at its right, so every cloud in a list
/// is in one column whatever the times read. The code cell is the agent's
/// code then one space before the panel's edge, right-aligned in the code
/// column: the blanks that pad it to the column's width come first, before
/// the cloud, so every code ends in one column and a cloud stays beside
/// its code. With no code column both are empty.
///
/// The renderer draws these cells and the hit-testing finds the buttons
/// and the code from them, so the two cannot drift apart.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AgentRowEnd<'a> {
    ago: Option<&'a str>,
    code: Option<&'a str>,
    code_width: usize,
    cloud: bool,
    /// The pointer is on the code, which underlines it as a link
    code_underlined: bool,
}

impl<'a> AgentRowEnd<'a> {
    /// The end of a row with a time and no code column, as project and
    /// archive rows have.
    pub const fn time(ago: Option<&'a str>) -> Self {
        Self {
            ago,
            code: None,
            code_width: 0,
            cloud: false,
            code_underlined: false,
        }
    }

    /// This end with a cloud column, when `cloud`: a cloud agent's row.
    #[must_use]
    pub const fn with_cloud(self, cloud: bool) -> Self {
        Self { cloud, ..self }
    }

    /// This end with its code underlined as a link under the pointer,
    /// when `underlined` ([`Self::code_spans`]).
    #[must_use]
    pub const fn with_code_underlined(self, underlined: bool) -> Self {
        Self {
            code_underlined: underlined,
            ..self
        }
    }

    /// The end of an agent row: the time alone. Agent rows have no code
    /// column; only roster rows show a code (the definition's
    /// abbreviation), so names get the whole width.
    pub fn agent(ago: Option<&'a str>) -> Self {
        Self::time(ago)
    }

    /// The end of a roster row, in a list `width` columns wide whose
    /// abbreviation column is `column_width` columns (0 for none): no
    /// time, then the definition's `abbreviation` laid out as a code. The
    /// column is dropped when it would leave the name fewer than
    /// [`MIN_NAME_BESIDE_CODE`] columns. Roster rows have no buttons.
    pub fn definition(
        width: usize,
        (abbreviation, column_width): (Option<&'a str>, usize),
    ) -> Self {
        Self::coded_if_room(
            width,
            agent_row_lead(0),
            None,
            (abbreviation, column_width),
            false,
        )
    }

    /// The end with `code` in a column `code_width` wide when the row,
    /// `width` columns with `taken` of them before the name and after it
    /// besides this end, leaves the name at least [`MIN_NAME_BESIDE_CODE`]
    /// columns; else the time alone.
    fn coded_if_room(
        width: usize,
        taken: usize,
        ago: Option<&'a str>,
        (code, code_width): (Option<&'a str>, usize),
        has_buttons: bool,
    ) -> Self {
        if code_width == 0 {
            return Self::time(ago);
        }
        let with_code = Self {
            code,
            code_width,
            ..Self::time(ago)
        };
        let around = taken + text_width(&with_code.text(has_buttons));
        if width.saturating_sub(around) >= MIN_NAME_BESIDE_CODE {
            with_code
        } else {
            Self::time(ago)
        }
    }

    /// The cloud column, blank: the row draws its cloud into it. Empty on
    /// a row without one.
    pub fn cloud_cell(&self) -> String {
        if self.cloud {
            " ".repeat(CLOUD_COLUMNS)
        } else {
            String::new()
        }
    }

    /// The time cell, for a row whose buttons show when `has_buttons`.
    pub fn time_cell(&self, has_buttons: bool) -> String {
        match self.ago {
            ago if self.cloud && self.code_width == 0 => {
                format!("{:>1$} ", ago.unwrap_or_default(), TIME_COLUMNS - 1)
            }
            Some(ago) => format!(" {ago} "),
            None if has_buttons || self.code_width > 0 => " ".to_string(),
            None => String::new(),
        }
    }

    /// The blanks that fill the code column left of a code narrower than
    /// it, drawn before the cloud column so the cloud stays beside its
    /// code: empty with no code column.
    pub fn code_pad(&self) -> String {
        if self.code_width == 0 {
            return String::new();
        }
        let code = self.code.unwrap_or_default();
        " ".repeat(self.code_width.saturating_sub(text_width(code)))
    }

    /// The code cell, the code then one space: empty with no code column.
    pub fn code_cell(&self) -> String {
        if self.code_width == 0 {
            return String::new();
        }
        format!("{} ", self.code.unwrap_or_default())
    }

    /// The columns of the code's own text, without the space after it,
    /// on a row `width` columns wide: where the pointer opens what the
    /// code stands for. `None` with no code column or no code.
    pub fn code_columns(&self, width: usize) -> Option<Range<usize>> {
        let code = self.code.filter(|code| !code.is_empty())?;
        if self.code_width == 0 {
            return None;
        }
        let end = width.checked_sub(1)?;
        let start = end.checked_sub(text_width(code))?;
        Some(start..end)
    }

    /// The code cell drawn in `style`: one span at rest, as
    /// [`Self::code_cell`] reads; while underlined, the code as a link
    /// under the pointer ([`link_style`]) and the space after it plain.
    /// Empty with no code column.
    pub fn code_spans(&self, style: Style) -> Vec<Span<'static>> {
        let cell = self.code_cell();
        match self.code.filter(|code| !code.is_empty()) {
            _ if cell.is_empty() => Vec::new(),
            Some(code) if self.code_underlined => vec![
                Span::styled(code.to_owned(), link_style(style, true)),
                Span::styled(" ", style),
            ],
            _ => vec![Span::styled(cell, style)],
        }
    }

    /// The whole text right of the buttons: the code column's padding,
    /// the cloud column, the time cell, then the code cell.
    pub fn text(&self, has_buttons: bool) -> String {
        self.code_pad() + &self.cloud_cell() + &self.time_cell(has_buttons) + &self.code_cell()
    }
}

fn text_width(text: &str) -> usize {
    text.width()
}

fn columns(text: &str) -> u16 {
    u16::try_from(text_width(text)).unwrap_or(u16::MAX)
}

/// Columns of `button` as drawn, its padding included.
fn button_columns(button: AgentButton) -> u16 {
    u16::try_from(button.button().width()).unwrap_or(u16::MAX)
}

/// Column where `button`'s box starts on an agent's row in the projects
/// list, counted from the row's left edge, for a row `width` columns wide
/// that ends in `end`. The renderer lays the row out from the same
/// pieces: each button's [`AgentButton::button`] in [`AgentButton::ALL`]
/// order, then [`AgentRowEnd::text`], flush with the right edge.
fn agent_button_start(width: u16, end: &AgentRowEnd<'_>, button: AgentButton) -> u16 {
    let from: u16 = AgentButton::ALL
        .iter()
        .skip_while(|&&b| b != button)
        .map(|&b| button_columns(b))
        .fold(0, u16::saturating_add);
    width.saturating_sub(columns(&end.text(true)).saturating_add(from))
}

/// Column of `button`'s icon on an agent's row in the projects list:
/// where its box starts ([`agent_button_start`]) plus the button's
/// padding.
pub fn agent_button_offset(width: u16, end: &AgentRowEnd<'_>, button: AgentButton) -> u16 {
    let padding = u16::try_from(button.button().size.padding()).unwrap_or(u16::MAX);
    agent_button_start(width, end, button).saturating_add(padding)
}

/// The button at column `offset` of an agent's row laid out as
/// [`agent_button_offset`] says. Each button takes its whole box, its
/// padding included, so the zones meet and don't overlap.
pub fn agent_button_at(width: u16, end: &AgentRowEnd<'_>, offset: u16) -> Option<AgentButton> {
    AgentButton::ALL.into_iter().find(|&button| {
        let start = agent_button_start(width, end, button);
        let stop = start.saturating_add(button_columns(button)).min(width);
        (start..stop).contains(&offset)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_archive_button_is_the_small_icon_button() {
        let button = AgentButton::Archive.button();
        assert_eq!(button.size, ButtonSize::Small);
        assert_eq!(button.content, ButtonContent::Icon(Icon::Archive));
        assert_eq!(
            button.text(false),
            format!(" {} ", Icon::Archive.fallback())
        );
        assert_eq!(button.width(), 2 + 2 * ButtonSize::Small.padding());
    }

    #[test]
    fn the_buttons_box_ends_where_the_time_starts_and_is_its_click_zone() {
        let width = 30;
        for end in [
            AgentRowEnd::time(Some("5m")),
            AgentRowEnd::time(None),
            AgentRowEnd::time(Some("now")).with_cloud(true),
        ] {
            let button = AgentButton::Archive;
            let columns = button_columns(button);
            let start = width - columns - columns_of(&end);
            let icon = agent_button_offset(width, &end, button);
            assert_eq!(icon, start + 1, "the icon after the button's padding");
            assert_eq!(agent_button_at(width, &end, start.saturating_sub(1)), None);
            for offset in start..start + columns {
                assert_eq!(agent_button_at(width, &end, offset), Some(button));
            }
            assert_eq!(agent_button_at(width, &end, start + columns), None);
        }
    }

    fn columns_of(end: &AgentRowEnd<'_>) -> u16 {
        columns(&end.text(true))
    }

    #[test]
    fn codes_of_any_length_end_in_one_column_with_the_cloud_beside_each() {
        let ends = |cloud: bool| -> Vec<String> {
            ["MQ", "SV", "COO2", "RUS376"]
                .map(|code| {
                    AgentRowEnd::definition(40, (Some(code), 6))
                        .with_cloud(cloud)
                        .text(false)
                })
                .to_vec()
        };
        for cloud in [false, true] {
            let texts = ends(cloud);
            let gap = if cloud { CLOUD_COLUMNS + 1 } else { 1 };
            for (text, code) in texts.iter().zip(["MQ", "SV", "COO2", "RUS376"]) {
                assert_eq!(text_width(text), text_width(&texts[3]), "{text:?}");
                let snug = format!("{}{code} ", " ".repeat(gap));
                assert!(text.ends_with(&snug), "{text:?} ends in {snug:?}");
            }
        }
        assert_eq!(ends(false)[0], "     MQ ");
        assert_eq!(ends(true)[0], "         MQ ");
    }

    #[test]
    fn the_code_columns_end_one_column_before_the_rows_edge() {
        let cases: [(AgentRowEnd<'_>, usize, Option<Range<usize>>); 5] = [
            (
                AgentRowEnd::definition(40, (Some("MQ"), 6)),
                40,
                Some(37..39),
            ),
            (
                AgentRowEnd::definition(40, (Some("RUS376"), 6)),
                40,
                Some(33..39),
            ),
            (AgentRowEnd::time(Some("5m")), 40, None),
            (AgentRowEnd::definition(40, (None, 6)), 40, None),
            (AgentRowEnd::definition(8, (Some("RUS376"), 6)), 8, None),
        ];
        for (end, width, columns) in cases {
            assert_eq!(end.code_columns(width), columns, "{end:?}");
            if let Some(columns) = columns {
                let text = end.text(false);
                let at = width - text_width(&text);
                let shown: String = text
                    .chars()
                    .skip(columns.start - at)
                    .take(columns.len())
                    .collect();
                assert_eq!(Some(shown.as_str()), end.code, "drawn there");
            }
        }
    }

    #[test]
    fn an_underlined_code_is_a_link_and_the_space_after_it_is_not() {
        use ratatui::style::{Color, Modifier};
        let style = Style::default().fg(Color::Gray);
        let end = AgentRowEnd::definition(40, (Some("RUS376"), 6));
        assert_eq!(end.code_spans(style), [Span::styled("RUS376 ", style)]);
        let lit = end.with_code_underlined(true).code_spans(style);
        assert_eq!(lit.len(), 2, "{lit:?}");
        assert_eq!(lit[0].content, "RUS376");
        assert!(lit[0].style.add_modifier.contains(Modifier::UNDERLINED));
        assert_eq!(lit[0].style.fg, Some(Color::Gray), "its own color");
        assert_eq!(lit[1], Span::styled(" ", style));
        let none = AgentRowEnd::time(None).with_code_underlined(true);
        assert!(none.code_spans(style).is_empty());
    }
}
