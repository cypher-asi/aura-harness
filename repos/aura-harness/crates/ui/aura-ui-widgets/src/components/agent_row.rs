//! The right end of an agent's row in the projects list and roster: its
//! buttons, time and code cells, shared by the renderer that draws them
//! and the hit-testing that finds the buttons.

use super::list_row::TIME_COLUMNS;
use crate::animation::AURA_WIDTH;
use aura_ui::icon::Icon;
use unicode_width::UnicodeWidthStr;

/// Columns of a cloud agent's cloud column: a blank, then its cloud and
/// what follows it (`☁ !`, the blank the desktop's cloud icon spans and
/// the `!` of a node that couldn't be updated).
pub const CLOUD_COLUMNS: usize = 4;

/// Glyph of the archive button drawn on a hovered agent's row in the
/// projects list: [`Icon::Close`]'s plain glyph, what a terminal shows and
/// what the hit-testing counts. A front end that draws icons itself
/// shows [`Icon::Archive`] in its cell instead ([`AgentButton::drawn`]).
pub const AGENT_ARCHIVE_GLYPH: &str = Icon::Close.fallback();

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

    pub const fn glyph(self) -> &'static str {
        match self {
            Self::Archive => AGENT_ARCHIVE_GLYPH,
        }
    }

    /// What the button draws: a space, then its glyph.
    pub fn label(self) -> String {
        format!(" {}", self.glyph())
    }

    /// The icon a front end that draws icons itself shows for the button.
    pub const fn icon(self) -> Icon {
        match self {
            Self::Archive => Icon::Archive,
        }
    }

    /// What the button draws, as [`Self::label`] or, when `icons`, a space
    /// then its icon's private-use character. That takes the glyph's one
    /// column: the icon is drawn across it and the cell after it, which is
    /// always blank, as the cloud column and the time cell start with one.
    pub fn drawn(self, icons: bool) -> String {
        if icons {
            format!(" {}", self.icon().hosted().trim_end())
        } else {
            self.label()
        }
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
/// with the right edge: a cloud agent's cloud column, the time cell, then
/// the code cell (on roster rows, the definition's abbreviation).
///
/// The cloud column is [`CLOUD_COLUMNS`] wide, on a cloud agent's row
/// only. The time cell is the time with a space on each side (` 5m `).
/// With no time it is a single space, which keeps the last button or the
/// code off the time's place, or nothing on a row with neither buttons nor
/// a code column. Beside a cloud with no code column it is always
/// [`TIME_COLUMNS`] wide, the time at its right, so every cloud in a list
/// is in one column whatever the times read. The code cell is the agent's
/// code, left-aligned and padded to the code column's width so codes line
/// up, then one space before the panel's edge; with no code column it is
/// empty.
///
/// The renderer draws these cells and the hit-testing finds the buttons
/// from them, so the two cannot drift apart.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AgentRowEnd<'a> {
    ago: Option<&'a str>,
    code: Option<&'a str>,
    code_width: usize,
    cloud: bool,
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
        }
    }

    /// This end with a cloud column, when `cloud`: a cloud agent's row.
    #[must_use]
    pub const fn with_cloud(self, cloud: bool) -> Self {
        Self { cloud, ..self }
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
            ago,
            code,
            code_width,
            cloud: false,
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

    /// The code cell: empty with no code column.
    pub fn code_cell(&self) -> String {
        if self.code_width == 0 {
            return String::new();
        }
        let code = self.code.unwrap_or_default();
        let pad = self.code_width.saturating_sub(text_width(code));
        format!("{code}{} ", " ".repeat(pad))
    }

    /// The whole text right of the buttons: the cloud column, the time
    /// cell, then the code cell.
    pub fn text(&self, has_buttons: bool) -> String {
        self.cloud_cell() + &self.time_cell(has_buttons) + &self.code_cell()
    }
}

fn text_width(text: &str) -> usize {
    text.width()
}

fn columns(text: &str) -> u16 {
    u16::try_from(text_width(text)).unwrap_or(u16::MAX)
}

/// Column of `button`'s glyph on an agent's row in the projects list,
/// counted from the row's left edge, for a row `width` columns wide that
/// ends in `end`. The renderer lays the row out from the same pieces:
/// each button's [`AgentButton::label`] in [`AgentButton::ALL`] order,
/// then [`AgentRowEnd::text`], flush with the right edge.
pub fn agent_button_offset(width: u16, end: &AgentRowEnd<'_>, button: AgentButton) -> u16 {
    let after: u16 = AgentButton::ALL
        .iter()
        .skip_while(|&&b| b != button)
        .skip(1)
        .map(|b| columns(&b.label()))
        .fold(0, u16::saturating_add);
    let glyph = columns(button.glyph());
    width.saturating_sub(
        columns(&end.text(true))
            .saturating_add(after)
            .saturating_add(glyph),
    )
}

/// The button at column `offset` of an agent's row laid out as
/// [`agent_button_offset`] says. Each button takes its glyph and the space
/// left of it, so the zones don't overlap; the last also takes the space
/// between it and the time.
pub fn agent_button_at(width: u16, end: &AgentRowEnd<'_>, offset: u16) -> Option<AgentButton> {
    let last = AgentButton::ALL.len() - 1;
    AgentButton::ALL
        .iter()
        .enumerate()
        .find(|&(i, &button)| {
            let glyph = agent_button_offset(width, end, button);
            let end = glyph.saturating_add(columns(button.glyph()));
            let end = if i == last {
                end.saturating_add(1)
            } else {
                end
            };
            (glyph.saturating_sub(1)..end).contains(&offset)
        })
        .map(|(_, &button)| button)
}
