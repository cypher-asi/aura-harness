//! One item of a list, and the row it draws.
//!
//! A one-line item is its icon, name and what is said about it. An item
//! of a two-row list (a channel's MEMBERS, HISTORY, MEMORY, WORKFLOWS,
//! BENCH) also has the row under its name.

use super::Theme;
use crate::components::{
    cell_style, content_text, detail_row, list_row_ending, tree_row, AgentRowEnd, CellState,
    RowBadge, RowCloud, StatusIcon,
};
use ratatui::style::{Color, Style};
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
    /// What is said about it, muted after its name
    pub detail: Option<String>,
    /// A marker drawn right after the name, as plan mode's `(P)` or a
    /// fold chevron. A tree's rows only.
    pub badge: Option<ItemBadge>,
    /// At the row's right end
    pub end: Option<RowEnd>,
    /// Its cloud, in the end's cloud column, when it runs in the cloud
    pub cloud: Option<ItemCloud>,
    /// The row under the name, what a two-row item says about itself
    pub second: Option<SecondRow>,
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
            detail: None,
            badge: None,
            end: None,
            cloud: None,
            second: None,
        }
    }

    /// The item's rows `width` columns wide: its name, then the row under
    /// it when it has one.
    #[must_use]
    pub fn lines(&self, width: usize, theme: &Theme) -> Vec<Line<'static>> {
        let mut lines = vec![self.name_line(width, theme)];
        if let Some(second) = &self.second {
            let status = cell_style(theme, self.state, Style::default().fg(second.color));
            lines.push(detail_row(
                width,
                &second.guides,
                &second.text,
                (status.bg, status.text),
                theme,
            ));
        }
        lines
    }

    /// The item's name row `width` columns wide.
    #[must_use]
    pub fn line(&self, width: usize, theme: &Theme) -> Line<'static> {
        self.name_line(width, theme)
    }

    /// The name row.
    fn name_line(&self, width: usize, theme: &Theme) -> Line<'static> {
        let cell = cell_style(theme, self.state, content_text(theme));
        let mut end = match &self.end {
            None => AgentRowEnd::time(None),
            Some(RowEnd::Text(text)) => AgentRowEnd::time(Some(text)),
            Some(RowEnd::Code { code, column }) => {
                AgentRowEnd::definition(width, (code.as_deref(), *column))
            }
        };
        end = end.with_cloud(self.cloud.is_some());
        let icon = self.icon.clone();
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
                    &[],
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
