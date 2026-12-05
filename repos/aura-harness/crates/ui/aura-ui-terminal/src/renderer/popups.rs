//! The popups over the frame: the context card, the slash and mention
//! menus, the hover cards of a channel's agents at work and of a channel
//! member, and the right-click menu. Each is drawn as a terminal shows
//! it and says where it was drawn; together they are kept as the frame's
//! overlay (`app::Overlay`), with the cells under them as they were before
//! any popup, so the frame can be recorded for a front end as it is
//! with no popup open, and a front end paints them as a layer of their
//! own: nothing under a popup moves when it opens, is hovered or closes.
//!
//! A modal hides them all, and none is drawn under one.

use super::{
    channel_active_card, context_menu, context_popup, member_card, mention_menu, slash_menu,
};
use crate::app::Overlay;
use crate::{App, Theme};
use ratatui::{layout::Rect, Frame};

/// Draw the popups open over the frame, `chat` being the chat's body,
/// and keep them as the frame's overlay.
pub(super) fn render(frame: &mut Frame, chat: Rect, app: &mut App, theme: &Theme) {
    if app.modal().is_some() {
        app.set_overlay(Overlay::default());
        return;
    }
    // What the popups hide, before any of them is drawn over it.
    let under = frame.buffer_mut().clone();
    let mut areas = Vec::new();
    if app.shell_app().is_home() {
        areas.extend(context_popup::render(frame, chat, app, theme));
        areas.extend(slash_menu::render_slash_menu(frame, chat, app, theme));
        areas.extend(mention_menu::render_mention_menu(frame, chat, app, theme));
    }
    areas.extend(channel_active_card::render(frame, app, theme));
    areas.extend(member_card::render(frame, app, theme));
    areas.extend(context_menu::render_context_menu(frame, app, theme));
    app.set_overlay(Overlay::new(&under, areas));
}
