//! The footer's text buttons on the left of the status line: the
//! approval level, which opens its dropdown, and the model, which opens
//! the model picker. Each is its label and a column either side
//! (`padded_button`), marked as a small text `Button` so a front end that
//! draws pixels lights it as it does every button with words. The rest of
//! the line (the thinking level, the slug, alerts and stats) is text.

use crate::app::padded_button;
use crate::components::{Button, ButtonContent};
use crate::design::ButtonSize;
use crate::zui_look::cell_lines;
use crate::{App, Theme};
use ratatui::{layout::Rect, style::Style, Frame};

/// Where the footer's buttons sit among its parts, by index.
#[derive(Debug, Clone, Copy)]
pub(super) struct ButtonParts {
    /// The approval level's part
    pub(super) approval: usize,
    /// The model's part
    pub(super) model: usize,
}

/// A text button to draw on the footer's row.
struct TextButton<'a> {
    /// Its label's first column and width on the row, when it was placed
    placed: Option<(usize, usize)>,
    /// What it reads
    label: &'a str,
    /// What it takes while lit, over its padded cells
    lit: Option<Style>,
}

/// Draw the approval level and the model of the footer `row` as buttons,
/// where `placed` put their parts, and record where each went.
pub(super) fn draw_buttons(
    frame: &mut Frame,
    row: Rect,
    placed: &[Option<(usize, usize)>],
    parts: ButtonParts,
    app: &mut App,
    theme: &Theme,
) {
    let at = |index: usize| placed.get(index).copied().flatten();
    let approval = app.approval().map(crate::app::approval_label);
    let area = approval.and_then(|label| {
        let lit = app
            .approval_button_lit()
            .then(|| Style::default().bg(theme.colors.surface_hover));
        let placed = at(parts.approval);
        draw(frame, row, &TextButton { placed, label, lit })
    });
    app.set_approval_button_area(area);

    let area = super::indicators::model_label(app)
        .map(str::to_owned)
        .and_then(|label| {
            let lit = app
                .hovers_model_button()
                .then(|| crate::design::button_hover(theme));
            let placed = at(parts.model);
            draw(
                frame,
                row,
                &TextButton {
                    placed,
                    label: &label,
                    lit,
                },
            )
        });
    app.set_model_button_area(area);
}

/// Mark `button` on `row` and light it when it is lit. Returns the cells
/// it took, or `None` when its part was left out.
fn draw(frame: &mut Frame, row: Rect, button: &TextButton<'_>) -> Option<Rect> {
    let (start, width) = button.placed?;
    let at = |n: usize| u16::try_from(n).unwrap_or(u16::MAX);
    let rect = Rect {
        x: row.x.saturating_add(at(start)),
        width: at(width),
        height: 1,
        ..row
    };
    let cells = padded_button(rect).intersection(frame.area());
    if let Some(lit) = button.lit {
        cell_lines::ground(frame.buffer_mut(), cells, lit);
    }
    let mark = Button::new(
        ButtonContent::Label(button.label.to_owned()),
        ButtonSize::Small,
    );
    cell_lines::ground(frame.buffer_mut(), cells, mark.marked(Style::default()));
    Some(cells)
}
