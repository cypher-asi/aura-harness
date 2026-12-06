//! The card a plan shows as in the chat, in place of its `create_plan`
//! step: a label over the plan's title, and a chevron that folds and
//! unfolds it. A click anywhere else on it opens the plan.
//!
//! ```text
//! ╭──────────────────────────────────────────╮
//! │ Created Plan                             │
//! │ Scale aura to thousands of agents      › │
//! ╰──────────────────────────────────────────╯
//!
//! ╭──────────────────────────────────────────╮
//! │ Created Plan                             │
//! │ Scale aura to thousands of agents      ▾ │
//! │                                          │
//! │ Many agents at once.                     │
//! │                                          │
//! │ ○ Shard the store                        │
//! ╰──────────────────────────────────────────╯
//! ```
//!
//! A folded card is the first box above. An open one, the second, shows
//! the plan's overview and its to-dos under the title, and its chevron
//! points down. Which cards are open is the chat's to say: only the newest
//! plan starts open.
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

use super::info::wrap;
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

/// Columns at a card's right end, its chevron's, a click on which
/// folds or unfolds it rather than opening the plan.
pub const FOLD_COLUMNS: usize = 4;

/// What marks each to-do of an open card.
pub const TODO_MARK: &str = "○";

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
    /// The plan's overview, empty until it has arrived
    pub overview: String,
    /// What each of the plan's to-dos says, once they have arrived
    pub todos: Vec<String>,
    /// Whether it shows its overview and to-dos under its title
    pub open: bool,
}

impl PlanCard {
    /// The card of `step`, when it is a `create_plan` call still running
    /// or done; its title read from its arguments, whole or still
    /// streaming.
    /// Folded: the chat opens it.
    #[must_use]
    pub fn of(step: &ToolStep) -> Option<Self> {
        let state = Self::state_of(step)?;
        let args = parse_tool_args(&step.args);
        let text = |key: &str| {
            let text = args.get(key).and_then(|text| text.as_str());
            one_line(text.unwrap_or_default())
        };
        let todos = (args.get("todos").and_then(|todos| todos.as_array()))
            .map(|todos| {
                (todos.iter())
                    .filter_map(|todo| todo.get("content")?.as_str())
                    .map(one_line)
                    .collect()
            })
            .unwrap_or_default();
        Some(Self {
            title: text("name"),
            state,
            overview: text("overview"),
            todos,
            open: false,
        })
    }

    /// Whether `step` shows as a card: a `create_plan` call still running
    /// or done. Cheaper than [`Self::of`], which reads its arguments.
    #[must_use]
    pub fn is_card(step: &ToolStep) -> bool {
        Self::state_of(step).is_some()
    }

    fn state_of(step: &ToolStep) -> Option<PlanCardState> {
        if step.name != PLAN_TOOL {
            return None;
        }
        match step.status {
            ToolStatus::Running => Some(PlanCardState::Creating),
            ToolStatus::Success => Some(PlanCardState::Created),
            ToolStatus::Error | ToolStatus::Denied => None,
        }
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

    /// The chevron at the card's right end, at rest: down while it is
    /// `open`, else to the right.
    #[must_use]
    pub const fn chevron(theme: &Theme, open: bool) -> IconView {
        let icon = if open { Icon::FoldOpen } else { Icon::Submenu };
        IconView::new(icon, IconSize::Small, icon_color(theme))
    }

    /// The card's rows, `width` columns wide: [`PLAN_CARD_ROWS`] folded,
    /// and its overview and to-dos besides when open. The label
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
        let mut lines = vec![
            edge("╭", "╮"),
            self.label_row(inner, theme, shimmer),
            self.title_row(inner, theme, hosted),
        ];
        if self.open {
            lines.extend(self.open_rows(inner, theme));
        }
        lines.push(edge("╰", "╯"));
        lines
    }

    /// The rows an open card adds under its title, `inner` columns inside
    /// its borders: a blank, the overview wrapped, a blank, the to-dos.
    fn open_rows(&self, inner: usize, theme: &Theme) -> Vec<Line<'static>> {
        let room = inner.saturating_sub(2);
        let text = Style::default().fg(theme.colors.text);
        let mark = Style::default().fg(theme.colors.muted);
        let mut rows = Vec::new();
        if !self.overview.is_empty() {
            rows.push(body_row(Vec::new(), inner, theme));
            for line in wrap(&self.overview, room) {
                rows.push(body_row(vec![(line, text)], inner, theme));
            }
        }
        if !self.todos.is_empty() {
            rows.push(body_row(Vec::new(), inner, theme));
        }
        for todo in &self.todos {
            let todo = truncate_line(todo, room.saturating_sub(2));
            let parts = vec![(format!("{TODO_MARK} "), mark), (todo, text)];
            rows.push(body_row(parts, inner, theme));
        }
        rows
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
            Self::chevron(theme, self.open).span(hosted, fill),
            side(theme),
        ])
    }

    /// The to-do drawn on row `row` of a card [`Self::lines`] drew in
    /// `rows` rows: an open card's to-dos are its last rows but its
    /// bottom border. `None` on any other row, and on a folded card.
    #[must_use]
    pub fn todo_at_row(&self, row: usize, rows: usize) -> Option<usize> {
        if rows <= PLAN_CARD_ROWS {
            return None;
        }
        let first = rows.checked_sub(1 + self.todos.len())?;
        let index = row.checked_sub(first)?;
        (index < self.todos.len()).then_some(index)
    }

    /// Light a row of a card drawn by [`Self::lines`] as the pointer on
    /// it does: its fill becomes the hover fill and its chevron comes up
    /// to the item gray, as a button under the pointer does.
    pub fn light(line: &mut Line<'_>, theme: &Theme) {
        let chevrons = [Self::chevron(theme, false), Self::chevron(theme, true)];
        let is_chevron = |text: &str| {
            (chevrons.iter())
                .any(|chevron| text == chevron.text(false) || text == chevron.text(true))
        };
        for span in &mut line.spans {
            if span.style.bg == Some(card_fill(theme)) {
                span.style = span.style.bg(card_hover(theme));
            }
            if is_chevron(span.content.as_ref()) {
                span.style = span.style.fg(theme.colors.list_primary);
            }
        }
    }
}

/// A row inside an open card, `inner` columns between its borders: a
/// blank, then `parts` in their styles on the card's fill, padded out.
fn body_row(parts: Vec<(String, Style)>, inner: usize, theme: &Theme) -> Line<'static> {
    let fill = Style::default().bg(card_fill(theme));
    let used: usize = parts.iter().map(|(text, _)| text.width()).sum();
    let mut spans = vec![side(theme), Span::styled(" ", fill)];
    spans.extend((parts.into_iter()).map(|(text, style)| Span::styled(text, fill.patch(style))));
    spans.push(Span::styled(
        " ".repeat(inner.saturating_sub(1 + used)),
        fill,
    ));
    spans.push(side(theme));
    Line::from(spans)
}

/// `text` on one line, its runs of blanks and breaks one space.
fn one_line(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// A side of the card's border, on the chat's background.
fn side(theme: &Theme) -> Span<'static> {
    Span::styled("│", Style::default().fg(card_border(theme)))
}
