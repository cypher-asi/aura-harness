//! A QUEUE entry's details ([`crate::app::Dialog::MergeEntry`]), opened by
//! a click on its branch, in the app's standard dialog: the model
//! picker's box, [`crate::components::STANDARD_WIDTH`] wide and centred,
//! a close button on its border, scrolling when it is longer than the
//! screen. Its lines are QUEUE's (`channel_queue::entry_modal_doc`),
//! long values wrapped rather than cut; its links and buttons go to the
//! app by where they are on screen, and a selection over its text is lit
//! over it.

use super::with_notice;
use crate::components::{ListScroll, Modal, ModalArea};
use crate::renderer::channel_queue::{entry_modal_doc, link_areas};
use crate::{App, Theme};
use ratatui::layout::Rect;
use ratatui::Frame;

/// Draw the entry the modal shows, from the line it is scrolled to, and
/// tell the app where its links and its body went.
pub(super) fn render(frame: &mut Frame, app: &mut App, theme: &Theme) -> ModalArea {
    let screen = frame.area();
    let title = app.entry_modal_id().map_or_else(
        || "MERGE".to_string(),
        |id| format!("MERGE {}", id.to_uppercase()),
    );
    let modal = Modal::new(title, theme).closable(app.modal_close_lit(), app.host_icons());
    let modal = with_notice(modal, app, theme);
    let width = modal.body_width(screen).max(1);
    let doc = entry_modal_doc(app, width, theme);
    let lines = doc.as_ref().map_or_else(
        || {
            vec![ratatui::text::Line::from(
                "This merge is no longer in the queue",
            )]
        },
        |doc| doc.lines.clone(),
    );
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
    let area = modal.render(
        frame.buffer_mut(),
        screen,
        lines.into_iter().skip(first).collect(),
    );
    let links = doc.as_ref().map_or_else(Vec::new, |doc| {
        link_areas(doc, |line| line_area(area.body, line, first))
    });
    app.set_entry_modal_marks(links, area.body);
    if let Some(selection) = app.entry_modal_selection() {
        selection.highlight(frame.buffer_mut(), theme);
    }
    area
}

/// Where body line `line` is on screen, the body drawn in `body` from
/// line `first`; `None` once it is scrolled out.
fn line_area(body: Rect, line: usize, first: usize) -> Option<Rect> {
    let offset = u16::try_from(line.checked_sub(first)?).ok()?;
    (offset < body.height).then(|| Rect {
        y: body.y + offset,
        height: 1,
        ..body
    })
}
