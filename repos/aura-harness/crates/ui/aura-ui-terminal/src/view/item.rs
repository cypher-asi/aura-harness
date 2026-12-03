//! One item of a list, and the row it draws.
//!
//! A one-line item is its icon, name and what is said about it. An item
//! of a two-row list (a channel's MEMBERS, HISTORY, MEMORY, WORKFLOWS,
//! BENCH) also has the row under its name.

use super::Theme;
use crate::components::{
    cell_style, content_text, detail_row, list_row_ending, tree_row, wrapped_list_row, AgentButton,
    AgentRowEnd, CellState, RowBadge, RowCloud, StatusIcon,
};
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::Line;

/// One item of a list: its icon, its name and what is said about it.
#[derive(Debug, Clone, PartialEq)]
pub struct ListItem {
    pub state: CellState,
    /// Levels it is indented, under the item that started it
    pub depth: usize,
    /// In a list drawn as a tree, its lines up to the item: a column for
    /// each level above it, `│` where that level goes on, then the branch
    /// to it, `├` or `└`, which runs on to its name; empty at the top
    /// level, and empty for a row drawn on the tree's lines with none of
    /// its own. A tree's items have no detail.
    pub guides: Option<String>,
    /// Color of [`Self::guides`]'s lines. Unset lines are faint.
    pub guides_color: Option<Color>,
    pub icon: StatusIcon,
    /// What the item is: the list's first tier
    pub name: String,
    /// The name wrapped over these rows, when it takes more than one, as
    /// a task's title does. Empty for a name that stays on its row.
    pub titles: Vec<String>,
    /// The name is struck through
    pub struck: bool,
    /// The name's color when it is a failure or the accent, which a row
    /// keeps; anything else is drawn in the list's first tier
    pub name_color: Option<Color>,
    /// What is said about it, muted after its name
    pub detail: Option<String>,
    /// A marker drawn right after the name, as plan mode's `(P)` or a
    /// fold chevron. A tree's rows only.
    pub badge: Option<ItemBadge>,
    /// At the row's right end
    pub end: Option<RowEnd>,
    /// The end's color when it is not the row's muted time, as a
    /// project's "+" under the pointer
    pub end_color: Option<Color>,
    /// Buttons drawn left of the end while the pointer is on the row,
    /// as PROJECTS' archive button
    pub buttons: Vec<ItemButton>,
    /// The buttons are their icons' private-use characters, for a front
    /// end that draws icons itself (`AgentButton::drawn`), set for the
    /// whole list by `ListView::with_icons`
    pub icons: bool,
    /// Its cloud, in the end's cloud column, when it runs in the cloud
    pub cloud: Option<ItemCloud>,
    /// The row under the name, what a two-row item says about itself
    pub second: Option<SecondRow>,
    /// The row under the name is drawn in the color it was given, as
    /// TASKS' detail is, rather than in the list's second tier
    pub plain_second: bool,
    /// How far the row under the name has faded in from the background,
    /// as `(part, whole)`, while a channel member's turns from its step
    /// to its task; `None` for its own color. A lit row doesn't fade.
    pub second_fade: Option<(usize, usize)>,
}

/// A marker drawn right after an item's name, in its own color.
#[derive(Debug, Clone, PartialEq)]
pub struct ItemBadge {
    pub text: String,
    pub color: Color,
    /// A second marker right after it, in its own color
    pub then: Option<(String, Color)>,
    /// Words, set in the name's face; a shape keeps to its cells
    pub words: bool,
}

/// A button drawn on an item's row while the pointer is on it.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ItemButton {
    pub kind: AgentButton,
    pub color: Color,
}

/// A cloud agent's cloud, drawn in its row's cloud column.
#[derive(Debug, Clone, PartialEq)]
pub struct ItemCloud {
    pub text: String,
    pub color: Color,
}

/// The row under an item's name.
#[derive(Debug, Clone, PartialEq)]
pub struct SecondRow {
    /// The tree lines running on under the name, faint
    pub guides: String,
    pub text: String,
    /// The color the row was asked for; a failure keeps it and anything
    /// else is drawn in the list's second tier
    pub color: Color,
}

/// What an item's row ends in.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RowEnd {
    /// A time, a step number
    Text(String),
    /// A code in a column `column` wide, the width of the list's widest,
    /// as the roster's rows end in their abbreviations; left out of a row
    /// too narrow to keep the name readable beside it
    Code { code: Option<String>, column: usize },
}

impl ItemBadge {
    /// `badge` as an item's own marker.
    #[must_use]
    pub fn from_row(badge: RowBadge<'_>) -> Self {
        Self {
            text: badge.text.to_owned(),
            color: badge.color,
            then: badge.then.map(|(text, color)| (text.to_owned(), color)),
            words: badge.words,
        }
    }

    fn row(&self) -> RowBadge<'_> {
        RowBadge {
            text: &self.text,
            color: self.color,
            then: self
                .then
                .as_ref()
                .map(|(text, color)| (text.as_str(), *color)),
            words: self.words,
        }
    }
}

impl ItemCloud {
    fn row(&self) -> RowCloud<'_> {
        RowCloud {
            text: &self.text,
            color: self.color,
        }
    }
}

impl ListItem {
    /// The item `name` with `icon` and nothing more.
    #[must_use]
    pub fn new(state: CellState, icon: StatusIcon, name: impl Into<String>) -> Self {
        Self {
            state,
            depth: 0,
            guides: None,
            guides_color: None,
            icon,
            name: name.into(),
            titles: Vec::new(),
            struck: false,
            name_color: None,
            detail: None,
            badge: None,
            end: None,
            end_color: None,
            buttons: Vec::new(),
            icons: false,
            cloud: None,
            second: None,
            plain_second: false,
            second_fade: None,
        }
    }

    /// The item's rows `width` columns wide: its name, then the row under
    /// it when it has one.
    #[must_use]
    pub fn lines(&self, width: usize, theme: &Theme) -> Vec<Line<'static>> {
        let mut lines = if self.titles.is_empty() {
            vec![self.name_line(width, theme)]
        } else {
            self.wrapped(width, theme)
        };
        if let Some(second) = &self.second {
            lines.push(self.second_line(second, width, theme));
        }
        lines
    }

    /// The item's name row `width` columns wide.
    #[must_use]
    pub fn line(&self, width: usize, theme: &Theme) -> Line<'static> {
        self.name_line(width, theme)
    }

    /// The name's style: the list's first tier, a failure's or the
    /// accent's color when it has one, struck through when it is.
    fn name_style(&self, theme: &Theme) -> Style {
        let mut text = match self.name_color {
            Some(color) => Style::default().fg(color),
            None => content_text(theme),
        };
        if self.struck {
            text = text.add_modifier(Modifier::CROSSED_OUT);
        }
        text
    }

    /// The name wrapped over [`Self::titles`].
    fn wrapped(&self, width: usize, theme: &Theme) -> Vec<Line<'static>> {
        let end = match &self.end {
            Some(RowEnd::Text(text)) => Some(text.as_str()),
            _ => None,
        };
        wrapped_list_row(
            width,
            self.depth,
            self.icon.clone(),
            &self.titles,
            cell_style(theme, self.state, self.name_style(theme)),
            end,
        )
    }

    /// The row under the name.
    fn second_line(&self, second: &SecondRow, width: usize, theme: &Theme) -> Line<'static> {
        let (bg, text) = if self.plain_second {
            let cell = cell_style(theme, self.state, Style::default());
            let fg = if self.state == CellState::Selected {
                theme.colors.on_selection
            } else {
                second.color
            };
            (cell.bg, Style::default().fg(fg))
        } else {
            let status = cell_style(theme, self.state, Style::default().fg(second.color));
            (status.bg, status.text)
        };
        let mut line = detail_row(width, &second.guides, &second.text, (bg, text), theme);
        let fade = self
            .second_fade
            .filter(|_| self.state != CellState::Selected);
        // `detail_row` lays the row out as its guides, its text, then
        // the padding: only the text fades.
        if let (Some(progress), Some(text)) = (fade, line.spans.get_mut(1)) {
            let faded = |fg| crate::animation::fade_color(fg, progress, theme);
            text.style.fg = text.style.fg.map(faded);
        }
        line
    }

    /// The name row.
    fn name_line(&self, width: usize, theme: &Theme) -> Line<'static> {
        let mut cell = cell_style(theme, self.state, self.name_style(theme));
        if let Some(color) = self.end_color {
            cell.time = color;
        }
        let mut end = match &self.end {
            None => AgentRowEnd::time(None),
            Some(RowEnd::Text(text)) => AgentRowEnd::time(Some(text)),
            Some(RowEnd::Code { code, column }) => {
                AgentRowEnd::definition(width, (code.as_deref(), *column))
            }
        };
        end = end.with_cloud(self.cloud.is_some());
        let icon = self.icon.clone();
        let buttons: Vec<_> = self
            .buttons
            .iter()
            .map(|button| (button.kind, button.color))
            .collect();
        match &self.guides {
            Some(guides) => {
                let color = self.guides_color.unwrap_or(theme.colors.faint);
                tree_row(
                    width,
                    (guides, color),
                    icon,
                    (&self.name, self.badge.as_ref().map(ItemBadge::row)),
                    cell,
                    (&end, self.cloud.as_ref().map(ItemCloud::row)),
                    (&buttons, self.icons),
                )
            }
            None => list_row_ending(
                width,
                self.depth,
                icon,
                (&self.name, self.detail.as_deref()),
                cell,
                &end,
            ),
        }
    }
}
