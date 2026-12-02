//! The help dialog: the commands, the keys, and the keys of the dialogs,
//! which show none themselves. It scrolls when the screen is too short
//! for it.

use super::with_notice;
use crate::app::help_text;
use crate::components::{Info, ListScroll, Modal, ModalArea, Value};
use crate::{App, Theme};
use ratatui::{text::Line, Frame};

/// Columns of the keys, before what they do.
const KEYS_WIDTH: usize = 24;

/// Draw the help, from the line it is scrolled to.
pub(super) fn render(frame: &mut Frame, app: &mut App, theme: &Theme) -> ModalArea {
    let screen = frame.area();
    let modal = with_notice(Modal::new("HELP", theme), app, theme);
    let lines = help_lines(modal.body_width(screen), theme);
    let total = lines.len();
    let visible = modal.body_room(screen).min(total);
    let first = app.help_scroll().min(total - visible);
    app.set_help_scroll(first);
    let modal = modal.scroll(ListScroll {
        top: 0,
        visible,
        total,
        first,
    });
    modal.render(
        frame.buffer_mut(),
        screen,
        lines.into_iter().skip(first).collect(),
    )
}

/// Every section of the help, `width` columns wide.
fn help_lines(width: usize, theme: &Theme) -> Vec<Line<'static>> {
    let mut info = Info::new(width.max(1), theme)
        .label_width(KEYS_WIDTH)
        .wrap_values();
    for (title, entries) in help_text::SECTIONS {
        info.section(title, None);
        for (keys, what) in entries {
            info.fact(keys, what, Value::Plain);
        }
    }
    info.into_lines()
}
