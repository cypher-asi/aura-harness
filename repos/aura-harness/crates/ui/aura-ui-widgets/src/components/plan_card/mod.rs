//! The card a plan shows as in the chat, in place of its `create_plan`
//! step: a label over the plan's title, and a chevron that says a click
//! opens it.
//!
//! ```text
//! ╭──────────────────────────────────────────╮
//! │ Created Plan                             │
//! │ Scale aura to thousands of agents      › │
//! ╰──────────────────────────────────────────╯
//! ```
//!
//! While the call is still running the label reads [`CREATING_LABEL`],
//! swept by the working line's shimmer, and the title shows once its
//! argument has arrived; once the plan is saved it reads
//! [`CREATED_LABEL`]. A call that failed or was denied is no card, and
//! stays an ordinary step.
//!
//! These are the terminal's rows: a rounded box of line characters
//! across the chat's width, its inside on [`card_fill`]. A terminal
//! cannot centre the chevron between two rows, so it ends the title's
//! row; a front end that draws pixels lays the card out itself from
//! [`PlanCard`].

#[cfg(test)]
mod tests;

use super::{truncate_line, IconView, ToolStatus, ToolStep};
use crate::animation::shimmer_spans;
use crate::design::{card_border, card_fill, card_hover, icon_color, IconSize};
use crate::themes::Theme;
use aura_ui::format::parse_tool_args;
use aura_ui::icon::Icon;
use ratatui::style::Style;
use ratatui::text::{Line, Span};
use unicode_width::UnicodeWidthStr;

/// The tool whose calls show as plan cards.
pub const PLAN_TOOL: &str = "create_plan";

/// The label while the plan is being written, as the user worded it.
pub const CREATING_LABEL: &str = "Creating plan...";

/// The label once the plan is saved.
pub const CREATED_LABEL: &str = "Created Plan";

/// Rows a card takes in a terminal: its border, label, title, border.
pub const PLAN_CARD_ROWS: usize = 4;

/// Fewest columns a card is drawn in: its borders, padding and chevron.
const MIN_WIDTH: usize = 8;

/// Columns of a row's inside besides its text: the blank before it, and
/// on the title's row the blank and the chevron after it.
const TITLE_CHROME: usize = 4;

/// How far along the plan is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum PlanCardState {
    /// The `create_plan` call is still running
    Creating,
    /// The plan is saved
    Created,
}

/// A plan as the chat's card shows it.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct PlanCard {
    /// The plan's name, empty until it has arrived
    pub title: String,
    pub state: PlanCardState,
}

impl PlanCard {
    /// The card of `step`, when it is a `create_plan` call still running
    /// or done; its title read from its arguments, whole or still
    /// streaming.
    #[must_use]
    pub fn of(step: &ToolStep) -> Option<Self> {
        if step.name != PLAN_TOOL {
            return None;
        }
        let state = match step.status {
            ToolStatus::Running => PlanCardState::Creating,
            ToolStatus::Success => PlanCardState::Created,
            ToolStatus::Error | ToolStatus::Denied => return None,
        };
        let args = parse_tool_args(&step.args);
        let name = args
            .get("name")
            .and_then(|name| name.as_str())
            .unwrap_or_default();
        Some(Self {
            title: name.split_whitespace().collect::<Vec<_>>().join(" "),
            state,
        })
    }

    /// Whether the plan is still being written.
    #[must_use]
    pub const fn is_creating(&self) -> bool {
        matches!(self.state, PlanCardState::Creating)
    }

    /// The label over the title.
    #[must_use]
    pub const fn label(&self) -> &'static str {
        match self.state {
            PlanCardState::Creating => CREATING_LABEL,
            PlanCardState::Created => CREATED_LABEL,
        }
    }

    /// The chevron at the card's right end, at rest.
    #[must_use]
    pub const fn chevron(theme: &Theme) -> IconView {
        IconView::new(Icon::Submenu, IconSize::Small, icon_color(theme))
    }

    /// The card's [`PLAN_CARD_ROWS`] rows, `width` columns wide. The label
    /// shimmers at frame `shimmer` while the plan is written, when given;
    /// `hosted` draws the chevron as the front end's icon.
    #[must_use]
    pub fn lines(
        &self,
        width: usize,
        theme: &Theme,
        (shimmer, hosted): (Option<usize>, bool),
    ) -> Vec<Line<'static>> {
        let inner = width.max(MIN_WIDTH) - 2;
        let border = Style::default().fg(card_border(theme));
        let edge = |left: &str, right: &str| {
            Line::from(Span::styled(
                format!("{left}{}{right}", "─".repeat(inner)),
                border,
            ))
        };
        vec![
            edge("╭", "╮"),
            self.label_row(inner, theme, shimmer),
            self.title_row(inner, theme, hosted),
            edge("╰", "╯"),
        ]
    }

    /// The label's row, `inner` columns inside its borders.
    fn label_row(&self, inner: usize, theme: &Theme, shimmer: Option<usize>) -> Line<'static> {
        let fill = Style::default().bg(card_fill(theme));
        let label = truncate_line(self.label(), inner.saturating_sub(2));
        let pad = inner.saturating_sub(1 + label.width());
        let mut spans = vec![side(theme), Span::styled(" ", fill)];
        match shimmer.filter(|_| self.is_creating()) {
            Some(frame) => spans.extend(shimmer_spans(
                &label,
                frame,
                fill,
                (theme.colors.muted, theme.colors.foreground),
            )),
            None => spans.push(Span::styled(label, fill.fg(theme.colors.muted))),
        }
        spans.push(Span::styled(" ".repeat(pad), fill));
        spans.push(side(theme));
        Line::from(spans)
    }

    /// The title's row, ending in the chevron, `inner` columns inside its
    /// borders.
    fn title_row(&self, inner: usize, theme: &Theme, hosted: bool) -> Line<'static> {
        let fill = Style::default().bg(card_fill(theme));
        let room = inner.saturating_sub(TITLE_CHROME);
        let title = truncate_line(&self.title, room);
        let pad = room.saturating_sub(title.width()) + 1;
        Line::from(vec![
            side(theme),
            Span::styled(" ", fill),
            Span::styled(title, fill.fg(theme.colors.text)),
            Span::styled(" ".repeat(pad), fill),
            Self::chevron(theme).span(hosted, fill),
            side(theme),
        ])
    }

    /// Light a row of a card drawn by [`Self::lines`] as the pointer on
    /// it does: its fill becomes the hover fill and its chevron comes up
    /// to the item gray, as a button under the pointer does.
    pub fn light(line: &mut Line<'_>, theme: &Theme) {
        let chevron = Self::chevron(theme);
        for span in &mut line.spans {
            if span.style.bg == Some(card_fill(theme)) {
                span.style = span.style.bg(card_hover(theme));
            }
            let text = span.content.as_ref();
            if text == chevron.text(false) || text == chevron.text(true) {
                span.style = span.style.fg(theme.colors.list_primary);
            }
        }
    }
}

/// A side of the card's border, on the chat's background.
fn side(theme: &Theme) -> Span<'static> {
    Span::styled("│", Style::default().fg(card_border(theme)))
}
