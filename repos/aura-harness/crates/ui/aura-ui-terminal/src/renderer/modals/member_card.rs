//! A channel member's card as a dialog ([`crate::app::Dialog::MemberCard`]),
//! opened by a click on the member's name in MEMBERS. It is the app's
//! standard dialog, titled `MEMBER`, with a close button on its border,
//! placed over the Chat panel rather than the whole window, so MEMBERS
//! stays in view beside it. Its lines are the hover card's
//! (`member_card::card_of` and `member_card::card_lines`), so the two say
//! the same; it scrolls when the card is longer than the room. Once the
//! member has left the channel it says so.

use super::with_notice;
use crate::components::{ListScroll, Modal, ModalArea};
use crate::renderer::member_card::{card_lines, card_of};
use crate::{App, Theme};
use ratatui::text::Line;
use ratatui::Frame;

/// The dialog's title.
const TITLE: &str = "MEMBER";

/// What the dialog says once its member is no longer listed.
pub(in crate::renderer) const GONE: &str = "No longer in this channel";

/// Draw the card of the member the dialog shows over the Chat panel, from
/// the line it is scrolled to.
pub(super) fn render(frame: &mut Frame, app: &mut App, theme: &Theme) -> ModalArea {
    let screen = app
        .areas
        .chat
        .map_or_else(|| frame.area(), |chat| chat.intersection(frame.area()));
    let modal = Modal::new(TITLE, theme).closable(app.modal_close_lit(), app.host_icons());
    let modal = with_notice(modal, app, theme);
    let width = modal.body_width(screen).max(1);
    let now_ms = aura_core_types::time::now_ms();
    let lines = app.member_card_member().map_or_else(
        || vec![Line::from(GONE)],
        |member| card_lines(&card_of(app, member), (width, now_ms), theme),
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
    modal.render(
        frame.buffer_mut(),
        screen,
        lines.into_iter().skip(first).collect(),
    )
}
