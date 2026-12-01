//! Pieces shared by the tabs of the side and Kernel panels, so every tab
//! draws its empty state and its text tone the same way. Each tab draws
//! into a [`super::chrome::Body`].
//!
//! List tabs follow the same rules: rows are drawn with
//! [`crate::components::list_row`], a status color only ever sits on a
//! row's icon, and every row reads in the list's two tiers: its name in
//! `list_primary` whatever its state, what is said about it in
//! `list_secondary`. Info tabs are [`crate::components::Info`] documents.
//! No tab spells out its keys.
//!
//! A list's rows are lit by the pointer, not by a keyboard cursor: the
//! row under it and the row whose menu is open are shaded ([`Lit`]), and
//! the row whose view is open over the chat is highlighted.

use crate::app::DetailView;
use crate::components::{truncate_record_info, CellState};
use crate::{App, SideScope, Theme};
use ratatui::{
    layout::Rect,
    style::Style,
    text::{Line, Span},
    widgets::Paragraph,
    Frame,
};

/// Whether a side-panel row is still in play. Its name reads the same
/// either way ([`name_style`]); the row's marker and its second tier say
/// how it stands:
///
/// | tab       | `Active`                                 | `Settled`                                    |
/// |-----------|------------------------------------------|----------------------------------------------|
/// | SANDBOX   | files and folders                        | dot entries, "more" rows                     |
/// | REPO      | changes, commits, open PRs, branches     | merged and closed PRs, gone branches, notes  |
/// | PROCESSES | running, idle, paused                    | exited, failed, killed                       |
/// | TRACE     | steps still pending                      | finished steps                               |
/// | TASKS     | open plans and todos, running/open tasks | done plans, closed todos, done/failed tasks  |
///
/// Status (ok, warning, error) is shown by the row's icon color only, never
/// by its text.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Tone {
    Active,
    Settled,
}

impl Tone {
    pub(super) const fn active_if(active: bool) -> Self {
        if active {
            Self::Active
        } else {
            Self::Settled
        }
    }
}

/// The name style of a row with `tone`. Both an active item and a settled
/// one are content text: the words of the item, in the content face.
pub(super) fn name_style(_tone: Tone, theme: &Theme) -> Style {
    crate::components::content_text(theme)
}

/// Columns kept clear on each side of a panel's empty message.
pub(super) const EMPTY_INDENT: usize = 2;

/// A tab's empty state: one muted line, indented two columns, cut to
/// `width` with an ellipsis rather than wrapped. Lists that build their
/// own lines use this too, so every empty state reads the same way.
pub(crate) fn empty_line(text: &str, width: u16, theme: &Theme) -> Line<'static> {
    let room = usize::from(width).saturating_sub(EMPTY_INDENT);
    let text = truncate_record_info(text, room);
    Line::from(Span::styled(
        format!("{}{text}", " ".repeat(EMPTY_INDENT)),
        Style::default().fg(theme.colors.muted),
    ))
}

/// Draw a tab's empty state: a single line, never wrapped.
pub(super) fn render_empty(frame: &mut Frame, inner: Rect, text: &str, theme: &Theme) {
    frame.render_widget(Paragraph::new(empty_line(text, inner.width, theme)), inner);
}

/// The rows of a list the pointer lights: the row under it, and the row
/// whose menu is open, which opening the menu highlighted.
#[derive(Debug, Clone, Copy)]
pub(super) struct Lit {
    hovered: Option<usize>,
    menu: Option<usize>,
}

impl Lit {
    /// `hovered` under the pointer, and `selected` while `menu_open`, the
    /// list's menu being open.
    pub(super) fn new(hovered: Option<usize>, (selected, menu_open): (usize, bool)) -> Self {
        let menu = menu_open.then_some(selected);
        Self { hovered, menu }
    }

    /// Row `index`'s state, highlighted when what it opens is `shown`
    /// over the chat.
    pub(super) fn state(self, index: usize, shown: bool) -> CellState {
        let shaded = self.hovered == Some(index) || self.menu == Some(index);
        CellState::of(shown, shaded)
    }
}

/// The id of the process shown over the chat, which lights its row in
/// PROCESSES and MEMBERS.
pub(super) fn shown_process(app: &App) -> Option<&str> {
    match app.detail_view() {
        Some(DetailView::Process(process)) => Some(&process.id),
        _ => None,
    }
}

/// Draw the empty state of a tab whose `hidden` items, `what` it lists,
/// all belong to other agents of the project than the active one.
pub(super) fn render_hidden(
    frame: &mut Frame,
    inner: Rect,
    (what, hidden): (&str, usize),
    theme: &Theme,
) {
    let message = format!("No {what} for this agent. {} {hidden}.", SideScope::BUTTON);
    render_empty(frame, inner, &message, theme);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_name_is_content_gray() {
        let theme = Theme::cyber();
        assert_eq!(
            name_style(Tone::Active, &theme).fg,
            Some(theme.colors.list_primary)
        );
        assert_eq!(
            name_style(Tone::Settled, &theme).fg,
            Some(theme.colors.list_primary)
        );
        assert_eq!(Tone::active_if(true), Tone::Active);
        assert_eq!(Tone::active_if(false), Tone::Settled);
    }

    #[test]
    fn an_empty_message_is_one_indented_line_even_when_narrow() {
        use ratatui::backend::TestBackend;
        use ratatui::Terminal;
        let theme = Theme::cyber();
        let mut terminal = Terminal::new(TestBackend::new(12, 3)).expect("test terminal");
        terminal
            .draw(|frame| {
                render_empty(
                    frame,
                    frame.area(),
                    "No messages between agents yet.",
                    &theme,
                );
            })
            .expect("draw");
        let buffer = terminal.backend().buffer();
        let rows: Vec<String> = (0..3)
            .map(|y| (0..12).map(|x| buffer[(x, y)].symbol()).collect())
            .collect();
        assert_eq!(rows[0], "  No messag…", "{rows:?}");
        assert!(rows[1].trim().is_empty(), "{rows:?}");
        assert!(rows[2].trim().is_empty(), "{rows:?}");
    }
}
