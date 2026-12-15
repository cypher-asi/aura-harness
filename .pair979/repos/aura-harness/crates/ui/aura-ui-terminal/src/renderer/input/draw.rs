//! Drawing the input box: its borders, the prompt, the placeholder, the
//! rows of typed text, the cursor and the stop button, where `super`'s
//! plan put them.

use super::{
    attach_button, button_pad, prompt_spans, stop_button, Plan, TextArea, PLACEHOLDER_GAP,
};
use crate::{
    app::{HoverTarget, InputRows},
    components::Button,
    App, Theme,
};
use aura_ui_widgets::zui_look::cell_lines;
use ratatui::{
    layout::Rect,
    style::Style,
    text::{Line, Span},
    Frame,
};

/// Draw the box's side and bottom borders, join them to the divider
/// above, and return the cells inside.
pub(super) fn render_box(frame: &mut Frame, area: Rect, app: &App, theme: &Theme) -> Rect {
    let block = crate::renderer::chrome::stacked_block(theme);
    let block = if app.editing_queued() {
        block.title_bottom(crate::renderer::queue_panel::editing_title(
            theme.colors.warning,
        ))
    } else if let Some(code) = app.review_edit_code() {
        block.title_bottom(crate::renderer::review_bar::editing_title(
            code,
            theme.colors.warning,
        ))
    } else if let Some(hint) = app.sidekick_input_hint() {
        // Notes' sidekick: what the next message carries.
        block.title_bottom(Line::from(Span::styled(
            hint,
            Style::default().fg(theme.colors.muted),
        )))
    } else {
        block
    };
    let inner = block.inner(area);
    block.draw(frame.buffer_mut(), area, theme);
    join_divider(frame, area, theme);
    inner
}

pub(super) fn render_prompt(
    frame: &mut Frame,
    plan: &Plan<'_>,
    inner: Rect,
    right: u16,
    theme: &Theme,
) {
    let prompt_width = plan.typing_x - plan.prompt_x;
    let prompt = Line::from(prompt_spans(plan.prompt, theme.colors.muted, theme));
    let area = Rect {
        x: plan.prompt_x,
        y: inner.y,
        width: prompt_width.min(right.saturating_sub(plan.prompt_x)),
        height: 1,
    };
    cell_lines::paragraph(frame.buffer_mut(), area, prompt, (0, false));
}

pub(super) fn render_placeholder(
    frame: &mut Frame,
    placeholder: String,
    text: &TextArea,
    theme: &Theme,
) {
    // Start one column past the cursor so its blink lands on a blank
    // cell instead of covering the placeholder's first letter.
    let shown = Span::styled(placeholder, Style::default().fg(theme.colors.muted));
    let area = Rect {
        x: text.x.saturating_add(PLACEHOLDER_GAP),
        y: text.y,
        width: text.width.saturating_sub(PLACEHOLDER_GAP),
        height: 1,
    };
    cell_lines::paragraph(frame.buffer_mut(), area, shown, (0, false));
}

pub(super) fn render_rows(
    frame: &mut Frame,
    rows: Vec<Vec<Span<'static>>>,
    shown: &InputRows,
    text: &TextArea,
) {
    // `rows` are the shown ones already, from the first shown on.
    for (i, row) in rows.into_iter().take(shown.visible).enumerate() {
        let y = text.y + u16::try_from(i).unwrap_or(u16::MAX);
        let area = Rect {
            x: text.x,
            y,
            width: text.width,
            height: 1,
        };
        cell_lines::paragraph(frame.buffer_mut(), area, Line::from(row), (0, false));
    }
}

pub(super) fn place_cursor(
    frame: &mut Frame,
    app: &App,
    cursor: (usize, usize),
    shown: &InputRows,
    text: &TextArea,
) {
    // A cursor scrolled out of view stays hidden rather than being drawn
    // on a row it is not on, and a modal hides the input and its cursor.
    let (first, visible) = (shown.top, shown.visible);
    let (row, col) = cursor;
    let cursor_shown = (first..first + visible).contains(&row);
    // Nor while keys go to a list's search, which draws its own caret.
    if cursor_shown && app.modal().is_none() && !app.typing_in_search() {
        let y = text.y + u16::try_from(row - first).unwrap_or(0);
        let x = text
            .x
            .saturating_add(u16::try_from(col).unwrap_or(u16::MAX));
        frame.set_cursor_position((x, y));
    }
}

/// Draw the attach button, a small [`Button`] of [`crate::Icon::Add`] (`+` in a
/// terminal) whose padding is the box's inset before it and the blank
/// cell after it, so the `+` stays at column `x` of the box's first row,
/// and return its cells. A front end that draws icons draws the `+`
/// across the glyph's cell and the next. It is lit while the pointer is
/// on it.
pub(super) fn render_attach_button(
    frame: &mut Frame,
    x: u16,
    inner: Rect,
    app: &App,
    theme: &Theme,
) -> Rect {
    let hovered = app.hover() == Some(HoverTarget::AttachButton);
    let button = attach_button(hovered);
    let x = x.saturating_sub(button_pad()).max(inner.x);
    let cell = button_cell(&button, x, inner);
    let span = button.span(theme, app.host_icons(), Style::default());
    cell_lines::paragraph(frame.buffer_mut(), cell, span, (0, false));
    cell
}

/// Draw the stop button at column `x` on the box's first row and return
/// its cells. Its icon is in the error color, and it is lit while the
/// pointer is on it like the other buttons.
pub(super) fn render_stop_button(
    frame: &mut Frame,
    x: u16,
    inner: Rect,
    app: &App,
    theme: &Theme,
) -> Rect {
    let button = stop_button(app.hover() == Some(HoverTarget::StopTurn));
    let cell = button_cell(&button, x, inner);
    let style = button
        .style(theme)
        .fg(crate::renderer::failure_color(theme));
    let text = button.text(app.host_icons());
    cell_lines::paragraph(
        frame.buffer_mut(),
        cell,
        Span::styled(text, style),
        (0, false),
    );
    cell
}

/// The cells of `button` at column `x` of the box's first row, clipped
/// to the box.
fn button_cell(button: &Button, x: u16, inner: Rect) -> Rect {
    let width = u16::try_from(button.width()).unwrap_or(u16::MAX);
    Rect {
        x,
        y: inner.y,
        width: width.min(inner.right().saturating_sub(x)),
        height: 1,
    }
}

/// Turn the bottom corners of the border above `area` into joints, so
/// that border reads as a line across one panel.
pub(in crate::renderer) fn join_divider(frame: &mut Frame, area: Rect, theme: &Theme) {
    crate::renderer::chrome::join_above(frame.buffer_mut(), area, theme);
}
