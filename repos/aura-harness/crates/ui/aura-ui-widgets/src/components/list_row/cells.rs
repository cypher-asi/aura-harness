//! How a list cell is drawn: its state, its colors, and the content
//! grays rows and chats share.

use crate::themes::Theme;
use ratatui::style::{Color, Style};

/// How a list cell is drawn, from strongest to weakest.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CellState {
    /// The keyboard cursor while the panel is focused, otherwise the agent
    /// shown in the chat.
    Selected,
    /// Under the pointer.
    Hovered,
    Normal,
}

impl CellState {
    pub const fn of(selected: bool, hovered: bool) -> Self {
        if selected {
            Self::Selected
        } else if hovered {
            Self::Hovered
        } else {
            Self::Normal
        }
    }
}

/// Colors for one list row. `icon` overrides the icon's own color.
#[derive(Debug, Clone, Copy)]
pub struct CellStyle {
    pub bg: Option<Color>,
    pub text: Style,
    pub(super) icon: Option<Color>,
    pub time: Color,
}

/// Marks a cell as content-face text: the desktop sets it in the
/// proportional face. Not a drawn underline, and never combined with
/// [`Modifier::UNDERLINED`]. The terminal UI takes the run out of the
/// cells and clears the mark (`zui_look::regions::collect`), so a
/// terminal never shows it.
pub(crate) const CONTENT_MARK: Color = Color::Rgb(0, 1, 2);

/// Marks a row's one-column icon glyph (an agent's dot, the spinner, a
/// `#` or `@` mark) for a front end that draws icons itself: it centres
/// the glyph across the two-cell icon column, where it draws a two-cell
/// icon such as the fold chevron, so the two line up. Not a drawn
/// underline. The terminal UI takes the run out of the cells and clears
/// the mark (`zui_look::regions::collect`), so a terminal never shows it.
pub(crate) const ICON_MARK: Color = Color::Rgb(0, 1, 4);

/// Marks a cell as terminal-face text inside prose: an identifier or
/// inline code (`design::terminal_text`). A front end that sets prose in
/// a proportional face keeps these cells monospace. Not a drawn
/// underline. The terminal UI clears it before a frame is shown, so a
/// terminal never shows it.
pub(crate) const TERMINAL_MARK: Color = Color::Rgb(0, 1, 5);

/// Whether `style` is content-face text, set in the proportional face by
/// a front end that has one.
#[must_use]
pub fn is_content(style: Style) -> bool {
    style.underline_color == Some(CONTENT_MARK)
}

/// `style` tagged as content-face text: the frame hands its cells on as a
/// content run (`zui_look::regions`).
#[must_use]
pub const fn content_face(style: Style) -> Style {
    style.underline_color(CONTENT_MARK)
}

/// `style` tagged as a one-column icon glyph to be centred across the
/// icon column: the frame hands its cell on as a centred-icon run
/// (`zui_look::regions`).
#[must_use]
pub const fn centred_icon(style: Style) -> Style {
    style.underline_color(ICON_MARK)
}

/// Whether `style` marks a row's one-column icon glyph to be centred
/// across the icon column ([`StatusIcon::hosted`](super::StatusIcon::hosted)).
#[must_use]
pub fn is_centred_icon(style: Style) -> bool {
    style.underline_color == Some(ICON_MARK)
}

/// `style` as content-face text with its colors as they are, for words
/// whose color is already settled, such as a button's words set as a
/// row's headline ([`as_content`] picks a list tier's color instead).
#[must_use]
pub fn in_content_face(style: Style) -> Style {
    style.underline_color(CONTENT_MARK)
}

/// Content-face text in a list's first tier: what an item is.
#[must_use]
pub fn content_text(theme: &Theme) -> Style {
    as_content(theme, Style::default())
}

/// `style` as content-face text, in one of a list's two tiers. A meta
/// gray (`muted`, `secondary`, `faint`) takes the second,
/// `list_secondary`; any other foreground the first, `list_primary`. A
/// failure, the accent, or text already on a selection fill keeps its
/// color.
#[must_use]
pub fn as_content(theme: &Theme, style: Style) -> Style {
    let colors = &theme.colors;
    let selected = style.fg == Some(colors.on_selection) && style.bg == Some(colors.selection);
    let second = [
        colors.muted,
        colors.secondary,
        colors.faint,
        colors.list_secondary,
    ];
    let fg = match style.fg {
        Some(color) if selected || color == colors.error || color == colors.success => color,
        Some(color) if second.contains(&color) => colors.list_secondary,
        _ => colors.list_primary,
    };
    style.fg(fg).underline_color(CONTENT_MARK)
}

/// A list item's first tier, what it is: its name, kind or title, in
/// `list_primary` and the content face. Pass it to [`cell_style`] for a
/// row whose name has no color of its own meaning. A selected row still
/// draws it in `on_selection`.
#[must_use]
pub fn list_primary(theme: &Theme) -> Style {
    content_text(theme)
}

/// A list item's second tier, what is said about it: its status, its
/// task, who and when, in `list_secondary` and the content face.
#[must_use]
pub fn list_secondary(theme: &Theme) -> Style {
    as_content(theme, Style::default().fg(theme.colors.list_secondary))
}

/// Content-face text in the chat's gray, `text`: words that read as the
/// chat does, such as a mail's body opened over it.
#[must_use]
pub fn chat_content(theme: &Theme) -> Style {
    Style::default()
        .fg(theme.colors.text)
        .underline_color(CONTENT_MARK)
}

/// Rows sit on the panel background, turn a subtle gray under the pointer,
/// and turn the selection color with dark text when selected. `text` is
/// the row's name style when nothing else applies: a name is the list's
/// first tier, set in the content face, whatever gray `text` says; a
/// failure or the accent keeps its color.
pub fn cell_style(theme: &Theme, state: CellState, text: Style) -> CellStyle {
    let colors = &theme.colors;
    let status = text
        .fg
        .is_some_and(|fg| fg == colors.error || fg == colors.success);
    let name = if status {
        text
    } else {
        text.fg(colors.list_primary)
    };
    fill_style(theme, state, as_content(theme, name))
}

/// [`cell_style`] for a menu or dialog row: the same fills, with `text`
/// left as given and on the terminal face.
pub fn fill_style(theme: &Theme, state: CellState, text: Style) -> CellStyle {
    let colors = &theme.colors;
    let plain = |text: Style| CellStyle {
        bg: None,
        text,
        icon: None,
        time: colors.muted,
    };
    match state {
        CellState::Selected => CellStyle {
            bg: Some(colors.selection),
            text: text.fg(colors.on_selection),
            icon: Some(colors.on_selection),
            time: colors.on_selection,
        },
        CellState::Hovered => CellStyle {
            bg: Some(colors.surface_hover),
            ..plain(text)
        },
        CellState::Normal => plain(text),
    }
}
