//! Input rendering: the prompt and what is being typed, at the bottom of
//! the Chat panel, growing upward as the text wraps. The Chat body's
//! bottom border is the line between them.
//!
//! ```text
//! │ ...                                  │
//! ├──────────────────────────────────────┤
//! │  →  Add a follow-up                  │
//! └──────────────────────────────────────┘
//! ```
//!
//! Typed newlines (Shift+Enter) start a new row. Past its most rows the
//! box follows the cursor, and the wheel over it scrolls the text until
//! the next edit or cursor move. While a turn runs a stop button sits at
//! the right end of the first row, and the text wraps before it:
//!
//! ```text
//! │  →  Add a follow-up                 ■  │
//! ```
//!
//! In the terminal the prompt has no box: it follows the output in the
//! Chat body, as a terminal's does (see `chat_panel::terminal`). The
//! stop button is the CHAT tab's only, so the terminal's prompt takes
//! the whole row.

mod cells;
mod composing;
mod draw;
mod inline;
mod native;
mod ring;
mod rows;
mod spans;
mod tokens;
#[cfg(test)]
mod wrap_tests;

pub(super) use draw::join_divider;
use draw::{
    place_cursor, render_attach_button, render_box, render_placeholder, render_prompt, render_rows,
    render_stop_button,
};
pub(super) use inline::show_input;
pub(in crate::renderer) use ring::{render_ring, Indicator};
use rows::shown_rows;
pub(in crate::renderer) use rows::split_rows;
#[cfg(test)]
pub(super) use spans::chat_spans;
use spans::select_spans;
pub(super) use spans::{prompt_spans, prose_spans};

use super::text::display_width;
use crate::components::{Button, ButtonContent};
use crate::design::ButtonSize;
use crate::{
    app::{AppState, ChatTab, InputRows},
    input_wrap::{row_starts, wrapped_cursor},
    App, Icon, Theme,
};
use ratatui::{layout::Rect, text::Span, Frame};

/// Rows the box's border adds to the rows of text: only the bottom one,
/// since the Chat body's bottom border sits on top of the text.
pub(super) const BOX_ROWS: u16 = 1;
/// Blank columns inside the border on each side of the text, as in the
/// panels.
const PAD: u16 = super::chrome::PAD_SIDE;
/// Prompt before a chat message.
/// The chat prompt: the arrow in the list row's icon column, the rest of
/// that column, then the space before the title, so what is typed starts
/// where a plan name and a to-do title start.
/// Its first column is the attach button: a `+` that asks for files.
const CHAT_PROMPT: &str = "+  ";
/// Most rows the input grows to; past this it scrolls with the cursor,
/// or with the wheel until the draft or the cursor changes.
const MAX_INPUT_ROWS: u16 = 8;
/// What the empty input says before the first message.
const FIRST_PLACEHOLDER: &str = "Ask anything";
/// What the empty input says once the conversation has started.
const FOLLOW_UP_PLACEHOLDER: &str = "Add a follow-up";
/// Blank columns between the cursor and the placeholder, so the cursor
/// does not sit on top of the placeholder's first letter.
/// No gap: the placeholder starts where typed text does, the same column
/// as a plan name and a to-do title.
const PLACEHOLDER_GAP: u16 = 0;
/// The button that stops the running turn: the stop icon alone, the
/// front end's own when it draws icons itself, a small icon [`Button`]
/// like the attach button, lit while `hovered`. It takes the same
/// columns either way.
fn stop_button(hovered: bool) -> Button {
    Button::new(ButtonContent::Icon(Icon::Stop), ButtonSize::Small).with_hover(hovered)
}

/// The attach button, the `+` that asks for files: a small [`Button`]
/// lit while `hovered`.
fn attach_button(hovered: bool) -> Button {
    Button::new(ButtonContent::Icon(Icon::Add), ButtonSize::Small).with_hover(hovered)
}

/// Blank columns a small button pads its content with on each side. The
/// stop button's is the blank between the typed text and its icon, and
/// its right one falls in the box's side padding.
fn button_pad() -> u16 {
    u16::try_from(ButtonSize::Small.padding()).unwrap_or(1)
}
/// Fewest columns the stop button leaves for typing; a narrower box goes
/// without it (Ctrl+C still stops the turn).
const MIN_TYPING: u16 = 8;

/// Where the input goes in a box spanning `area`'s columns.
struct Plan<'a> {
    prompt: &'a str,
    prompt_x: u16,
    typing_x: u16,
    /// Columns the typed text wraps at.
    width: usize,
    /// The rows of typed text on screen, each at most the typing width:
    /// only those of `shown`, so a draft of any length costs a box of
    /// rows to style and cut.
    rows: Vec<Vec<Span<'static>>>,
    /// Which of the text's rows are on screen.
    shown: InputRows,
    /// Char offsets where each row of the text starts
    starts: Vec<usize>,
    /// Row and column of the cursor within `rows`.
    cursor: (usize, usize),
    /// Chars of the text as drawn an input method is composing
    composing: Option<std::ops::Range<usize>>,
    /// Chars of the text as drawn that are selected
    selected: Option<std::ops::Range<usize>>,
    /// Shown in place of the text while nothing is typed.
    placeholder: Option<String>,
    /// Column of the stop button, shown on the first row while a turn
    /// runs and the box has room for it.
    stop_x: Option<u16>,
}

/// Lay out the input in a box spanning `area`'s columns, `visible` rows
/// of text tall; the selection is styled in unless the front end `host`s
/// the text, which shades it itself.
fn plan<'a>(area: Rect, app: &'a App, theme: &Theme, (visible, host): (usize, bool)) -> Plan<'a> {
    let shape = shape(area, app);
    let shown = shown_rows(app, shape.cursor, shape.rows(), visible);
    // Styling borrows the text, a span per token; only the rows on screen
    // are cut out and owned.
    let spans = if shape.command {
        super::command::command_spans(&shape.display, theme)
    } else if shape.prompt == CHAT_PROMPT {
        spans::draft_spans(&shape.display, theme, app)
    } else {
        prose_spans(&shape.display, theme, &[])
    };
    let spans = match shape.selected.clone().filter(|_| !host) {
        Some(selected) => select_spans(spans, &selected, theme),
        None => spans,
    };
    let window = shown.top..(shown.top + shown.visible).min(shape.rows());
    let rows = split_rows(&spans, &shape.starts, window);

    Plan {
        prompt: shape.prompt,
        prompt_x: shape.prompt_x,
        typing_x: shape.typing_x,
        width: shape.width,
        rows,
        shown,
        starts: shape.starts,
        cursor: shape.cursor,
        composing: shape.composing,
        selected: shape.selected,
        placeholder: shape.placeholder,
        stop_x: shape.stop_x,
    }
}

/// Where the input goes in a box spanning `area`'s columns and where its
/// text wraps, without the styled rows [`plan`] cuts from it: what the
/// layout needs to size the box.
struct Shape<'a> {
    prompt: &'a str,
    prompt_x: u16,
    typing_x: u16,
    width: usize,
    /// The text as drawn: typed, or masked for a secret, with what an
    /// input method composes set in at the cursor
    display: String,
    /// Whether the text is a shell command
    command: bool,
    /// Char offsets where each row of `display` starts
    starts: Vec<usize>,
    cursor: (usize, usize),
    /// Chars of `display` an input method is composing
    composing: Option<std::ops::Range<usize>>,
    /// Chars of `display` that are selected, while nothing is composed
    selected: Option<std::ops::Range<usize>>,
    placeholder: Option<String>,
    stop_x: Option<u16>,
}

impl Shape<'_> {
    /// Rows of text: one per wrapped row, and one more when the cursor
    /// sits past a full last row.
    fn rows(&self) -> usize {
        self.starts.len().max(self.cursor.0 + 1)
    }
}

/// See [`Shape`].
fn shape(area: Rect, app: &App) -> Shape<'_> {
    let input = app.input();
    let command = app.input_is_command();
    let (prompt, display_input, display_before) = prompt_and_display(app, command);
    let spliced = composing::splice(app, display_input, display_before);
    let prompt_width = u16::try_from(display_width(prompt)).unwrap_or(u16::MAX);
    let placeholder = placeholder(app, input, prompt).filter(|_| spliced.composing.is_none());
    let selected = selected_chars(app).filter(|_| spliced.composing.is_none());

    let prompt_x = if prompt == CHAT_PROMPT {
        area.x + 1 + u16::try_from(crate::components::ROW_INSET).unwrap_or(1)
    } else {
        area.x + 1 + PAD
    };
    let typing_x = prompt_x.saturating_add(prompt_width);
    let full_right = (area.x + area.width).saturating_sub(1 + PAD);
    let stop_x = stop_button_x(app, typing_x, full_right);
    // The text wraps before the button, so the layout's height (from
    // `input_rows`) and the drawn rows agree while it is shown.
    let right = text_right(stop_x, full_right);
    let width = usize::from(right.saturating_sub(typing_x).max(1));

    let starts = row_starts(&spliced.display, width);
    let cursor = wrapped_cursor(&spliced.display, &starts, spliced.before, width);

    Shape {
        prompt,
        prompt_x,
        typing_x,
        width,
        display: spliced.display,
        command,
        starts,
        cursor,
        composing: spliced.composing,
        selected,
        placeholder,
        stop_x,
    }
}

/// The prompt, the text as drawn (masked for a secret) and how many of
/// its chars sit before the cursor.
fn prompt_and_display(app: &App, command: bool) -> (&str, String, usize) {
    let input = app.input();
    let before_cursor = input.get(..app.cursor_pos()).unwrap_or(input);
    match app.state() {
        _ if command => (
            app.shell_prompt(),
            input.to_string(),
            before_cursor.chars().count(),
        ),
        AppState::LoginEmail => ("Email: ", input.to_string(), before_cursor.chars().count()),
        AppState::LinkCode => (
            "Code: ",
            "•".repeat(input.chars().count()),
            before_cursor.chars().count(),
        ),
        AppState::IntegrationInput => {
            let prompt = app.integration_prompt();
            let shown = if app.integration_input_is_secret() {
                "•".repeat(input.chars().count())
            } else {
                input.to_string()
            };
            (prompt, shown, before_cursor.chars().count())
        }
        AppState::AttachPath => (
            crate::app::ATTACH_PROMPT,
            input.to_string(),
            before_cursor.chars().count(),
        ),
        AppState::WorkflowInput => (
            app.workflow_prompt(),
            input.to_string(),
            before_cursor.chars().count(),
        ),
        AppState::LoginPassword => (
            "Password: ",
            "•".repeat(input.chars().count()),
            before_cursor.chars().count(),
        ),
        _ => (
            CHAT_PROMPT,
            input.to_string(),
            before_cursor.chars().count(),
        ),
    }
}

/// The chars of the input's text that are selected: a masked input
/// shows a dot per char, so the same chars of what is drawn.
fn selected_chars(app: &App) -> Option<std::ops::Range<usize>> {
    let range = app.input_selection()?;
    let chars = |end: usize| app.input().get(..end).map(|s| s.chars().count());
    Some(chars(range.start)?..chars(range.end)?)
}

/// What the empty chat input says in place of the text.
fn placeholder(app: &App, input: &str, prompt: &str) -> Option<String> {
    (input.is_empty() && prompt == CHAT_PROMPT).then(|| {
        // The channel app says who a message goes to; an app showing
        // nothing says what to pick first.
        if let Some(text) = app.app_placeholder() {
            text
        } else if app.messages().is_empty() {
            FIRST_PLACEHOLDER.to_string()
        } else {
            FOLLOW_UP_PLACEHOLDER.to_string()
        }
    })
}

/// Column where the stop button starts, its icon and label right-aligned
/// before the box's right padding (its own right padding in the box's),
/// while the agent on screen is busy and the box leaves [`MIN_TYPING`]
/// columns to type in beside it. Only the CHAT tab shows it: the
/// TERMINAL's prompt takes the whole row, and Ctrl+T stops a command
/// (Ctrl+C cancels, as ever).
fn stop_button_x(app: &App, typing_x: u16, right: u16) -> Option<u16> {
    // With no agent on screen there is no turn of its to stop.
    if !app.is_busy() || app.no_agent_on_screen() || app.chat_tab() == ChatTab::Terminal {
        return None;
    }
    let width = u16::try_from(stop_button(false).width()).ok()?;
    let x = (right + button_pad()).checked_sub(width)?;
    let typing = x.checked_sub(typing_x)?;
    (typing >= MIN_TYPING).then_some(x)
}

/// Column the typed text ends before: the stop button, whose padding is
/// the blank after the text, else `right`.
fn text_right(stop_x: Option<u16>, right: u16) -> u16 {
    stop_x.unwrap_or(right)
}

/// Rows of text the input wants in a box spanning `area`'s columns, at
/// most `max_rows` and never fewer than one. The box adds [`BOX_ROWS`].
pub(super) fn input_rows(area: Rect, app: &App, max_rows: u16) -> u16 {
    let rows = shape(area, app).rows();
    u16::try_from(rows)
        .unwrap_or(u16::MAX)
        .min(MAX_INPUT_ROWS)
        .min(max_rows)
        .max(1)
}

/// What [`render_input`] drew, for the app to hit-test and scroll by.
#[derive(Debug, Default)]
pub(super) struct InputDrawn {
    /// Cells of the stop button, if it was drawn
    pub(super) stop: Option<Rect>,
    /// Cell of the attach button, the `+` of the chat prompt, if drawn
    pub(super) attach: Option<Rect>,
    /// Columns the text wraps at, if the box was drawn
    pub(super) wrap_width: Option<usize>,
    /// Rows of text and which of them were shown, if the box was drawn
    pub(super) rows: Option<InputRows>,
    /// The text left for the front end to draw, while it hosts the chat
    pub(super) hosted: Option<crate::view::chat::HostedInput>,
    /// The rows of text drawn, for the pointer; none while hosted
    pub(super) cells: Option<crate::app::InputCells>,
    /// The cells of the image tokens drawn, by label, for a click to
    /// open; none while the front end hosts the text
    pub(super) tokens: Vec<(Rect, usize)>,
}

/// Narrowest input, its borders, padding and two columns of text.
pub(super) const MIN_WIDTH: u16 = 2 * (1 + PAD) + 2;

/// Render the input box into `area`, whose height is the rows of text
/// it gets (see [`input_rows`]) and the bottom border's. The row above
/// `area` is the Chat body's bottom border, already drawn.
pub(super) fn render_input(frame: &mut Frame, area: Rect, app: &App, theme: &Theme) -> InputDrawn {
    if area.height < BOX_ROWS + 1 || area.width < MIN_WIDTH {
        return InputDrawn::default();
    }
    let inner = render_box(frame, area, app, theme);
    // Handed over whenever the front end hosts the chat, a conversation
    // on screen or not: an empty, loading or welcome chat's first
    // message is typed (and composed by an input method) as later ones.
    render_text(frame, (area, inner), app, theme, app.host_chat())
}

/// The prompt, the typed text, the placeholder, the stop button and the
/// cursor, in `inner`, the cells of `area` inside its sides. With `host`
/// the typed text and the placeholder are handed over instead of drawn
/// ([`InputDrawn::hosted`]).
pub(super) fn render_text(
    frame: &mut Frame,
    (area, inner): (Rect, Rect),
    app: &App,
    theme: &Theme,
    host: bool,
) -> InputDrawn {
    let plan = plan(area, app, theme, (usize::from(inner.height), host));
    let wrap_width = plan.width;
    let right = inner.x + inner.width;
    render_prompt(frame, &plan, inner, right, theme);
    let attach = (plan.prompt == CHAT_PROMPT && plan.prompt_x < right)
        .then(|| render_attach_button(frame, plan.prompt_x, inner, app, theme));

    let typing_right = text_right(plan.stop_x, right).min(right);
    let text = TextArea {
        x: plan.typing_x,
        y: inner.y,
        width: typing_right.saturating_sub(plan.typing_x),
    };
    let stop = plan
        .stop_x
        .map(|x| render_stop_button(frame, x, inner, app, theme));
    let rows = plan.shown;
    let hosted = host.then(|| native::hosted(frame.buffer_mut(), &plan, &text, app));
    let tokens = if host {
        Vec::new()
    } else {
        token_areas(app, &plan, &text)
    };
    let cells = (!host).then(|| cells::input_cells(&plan, &text));
    if !host {
        if let Some(placeholder) = plan.placeholder {
            render_placeholder(frame, placeholder, &text, theme);
        }
        render_rows(frame, plan.rows, &rows, &text);
    }
    place_cursor(frame, app, plan.cursor, &rows, &text);
    InputDrawn {
        stop,
        attach,
        wrap_width: Some(wrap_width),
        rows: Some(rows),
        hosted,
        cells,
        tokens,
    }
}

/// The cells of the chat draft's image tokens as `plan` lays them out
/// in `text`.
fn token_areas(app: &App, plan: &Plan<'_>, text: &TextArea) -> Vec<(Rect, usize)> {
    if plan.prompt != CHAT_PROMPT || app.input_is_command() {
        return Vec::new();
    }
    let input = app.input();
    let chars = |byte: usize| input.get(..byte).map_or(0, |s| s.chars().count());
    let images: Vec<_> = (app.input_tokens().into_iter())
        .filter(|token| token.kind == crate::events::AttachmentKind::Image)
        .map(|token| {
            (
                chars(token.bytes.start)..chars(token.bytes.end),
                token.label,
            )
        })
        .collect();
    if images.is_empty() {
        return Vec::new();
    }
    let origin = tokens::Origin {
        x: text.x,
        y: text.y,
    };
    let cells = tokens::token_cells(input, (&plan.starts, plan.shown), &origin, &images);
    let right = text.x.saturating_add(text.width);
    (cells.into_iter())
        .filter_map(|(cell, label)| {
            let width = cell.width.min(right.saturating_sub(cell.x));
            (width > 0).then_some((Rect { width, ..cell }, label))
        })
        .collect()
}

/// Where the rows of typed text go: their column, first row and width.
struct TextArea {
    x: u16,
    y: u16,
    width: u16,
}
