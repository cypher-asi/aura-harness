//! The popups over the frame: the context card, the slash and mention
//! menus, the hover cards of a channel's agents at work, of a channel
//! member and of a merge, the right-click menu, and the power menu. Each is drawn as a
//! terminal shows it and says where it was drawn; together they are kept
//! as the frame's overlay (`app::Overlay`), with the cells under them as
//! they were before any popup, so the frame can be recorded for a front
//! end as it is with no popup open, and a front end paints them as a
//! layer of their own: nothing under a popup moves when it opens, is
//! hovered or closes, and no panel title bar under one is dropped.
//!
//! A modal hides them all, and none is drawn under one. The power menu
//! is the exception that proves it: it is the modal, and the one popup.

use super::{
    channel_active_card, context_menu, context_popup, member_card, mention_menu, merge_card,
    modals, slash_menu,
};
use crate::app::{Overlay, PowerStage};
use crate::{App, Theme};
use ratatui::{layout::Rect, Frame};

/// Draw the popups open over the frame, `chat` being the chat's body,
/// and keep them as the frame's overlay.
pub(super) fn render(frame: &mut Frame, chat: Rect, app: &mut App, theme: &Theme) {
    if app.modal().is_some() {
        let overlay = power_menu(frame, app, theme);
        app.set_overlay(overlay);
        app.set_context_card(None);
        app.set_mention_menu_area(None);
        return;
    }
    // What the popups hide, before any of them is drawn over it.
    let under = frame.buffer_mut().clone();
    let mut areas = Vec::new();
    let home = !app.page_in_chat_column();
    let card = home
        .then(|| {
            context_popup::render(frame, chat, app, theme)
                .or_else(|| super::plan_popup::render(frame, chat, app, theme))
        })
        .flatten();
    app.set_context_card(card);
    areas.extend(card.map(|(area, _)| area));
    // The menus open over the input box; with the box minimized on SWARM
    // there is nothing under them to type into.
    let menus = home && !app.input_hidden();
    let slash = menus
        .then(|| slash_menu::render_slash_menu(frame, chat, app, theme))
        .flatten();
    areas.extend(slash);
    let mention = menus
        .then(|| mention_menu::render_mention_menu(frame, chat, app, theme))
        .flatten();
    app.set_mention_menu_area(mention);
    areas.extend(mention);
    areas.extend(channel_active_card::render(frame, app, theme));
    areas.extend(member_card::render(frame, app, theme));
    areas.extend(merge_card::render(frame, app, theme));
    let context = context_menu::render_context_menu(frame, app, theme);
    #[cfg(test)]
    if mention.is_some() || slash.is_some() || !context.is_empty() {
        crate::golden_tests::note_overlay();
    }
    areas.extend(context);
    app.set_overlay(Overlay::new(&under, areas));
}

/// A field's text menu over the channel form, the modal it acts in,
/// drawn over it as the frame's one popup.
pub(super) fn render_over_modal(frame: &mut Frame, app: &mut App, theme: &Theme) {
    if !app.menu_over_form() {
        return;
    }
    let under = frame.buffer_mut().clone();
    let areas = context_menu::render_context_menu(frame, app, theme);
    #[cfg(test)]
    if !areas.is_empty() {
        crate::golden_tests::note_overlay();
    }
    app.set_overlay(Overlay::new(&under, areas));
}

/// The power menu as the frame's one popup, while it shows its menu
/// rather than a dialog; else no popup. Drawn into the grid as a dialog
/// is, it would cover the right column's title bar, which a front end
/// that draws the bars then leaves out.
fn power_menu(frame: &mut Frame, app: &mut App, theme: &Theme) -> Overlay {
    if !matches!(app.power_stage(), Some(PowerStage::Menu { .. })) {
        return Overlay::default();
    }
    let under = frame.buffer_mut().clone();
    match modals::render_power_menu(frame, app, theme) {
        Some(area) => Overlay::new(&under, [area]),
        None => Overlay::default(),
    }
}
