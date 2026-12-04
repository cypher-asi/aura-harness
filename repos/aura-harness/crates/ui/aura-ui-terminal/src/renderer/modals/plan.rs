//! The plan dialog: the plan a plan card in the chat opened, read as the
//! plan document view reads it, scrolling when it is longer than the
//! screen. A close button sits on its border; Esc, any key but those
//! that scroll, and a press off the box close it too.

use super::with_notice;
use crate::components::{ListScroll, Modal, ModalArea, WIDE_WIDTH};
use crate::renderer::plan_doc::plan_lines;
use crate::{App, Theme};
use ratatui::Frame;

/// Draw the plan, from the line it is scrolled to.
pub(super) fn render(frame: &mut Frame, app: &mut App, theme: &Theme) -> ModalArea {
    let screen = frame.area();
    let modal = Modal::new("PLAN", theme)
        .width(WIDE_WIDTH)
        .closable(app.modal_close_lit(), app.host_icons());
    let modal = with_notice(modal, app, theme);
    let width = modal.body_width(screen).max(1);
    let lines = (app.plan_dialog_doc())
        .map(|doc| plan_lines(doc, width, theme))
        .unwrap_or_default();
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
