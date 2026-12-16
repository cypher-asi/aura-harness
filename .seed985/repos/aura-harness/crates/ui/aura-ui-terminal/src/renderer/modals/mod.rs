//! The modal on top: the approval waiting for an answer, or the dialog
//! open under it. Only the one on top is drawn, through a [`Modal`],
//! which empties the whole screen around it so nothing underneath shows.
//! The power menu is the one modal that is no dialog: it empties nothing
//! and is drawn as a popup (`popups`), so a front end keeps the panels'
//! title bars under it.
//!
//! The HUD's notice is under the backdrop too, so a notification raised
//! while a modal is open, such as a folder that cannot be opened, is the
//! modal's status line instead.

mod approval;
mod context;
mod folder_picker;
mod form;
mod help;
mod image;
mod member_card;
mod merge_entry;
mod model_selector;
mod plan;
mod power;
mod project_info;

pub(super) use crate::app::channel_form::placement_name;
pub(super) use context::{
    body_width as context_body_width, lines as context_lines, meta as context_meta,
    TITLE as CONTEXT_TITLE,
};
#[cfg(test)]
pub(super) use member_card::GONE as MEMBER_CARD_GONE;
pub(super) use power::render_menu as render_power_menu;

use super::hud::notice_icon;
use crate::app::{Dialog, ModalKind};
use crate::components::Modal;
use crate::{App, Theme};
use ratatui::Frame;

/// Draw the modal on top, if any, and record where it went for the
/// pointer.
pub(super) fn render_modal_layer(frame: &mut Frame, app: &mut App, theme: &Theme) {
    // The viewer's image is handed over, and placed for Kitty, only in a
    // frame it is drawn on top in.
    if let Some(gallery) = app.gallery_mut() {
        gallery.hosted = None;
        gallery.drawn = None;
    }
    let area = match app.modal() {
        None => None,
        Some(ModalKind::Power) => power::render(frame, app, theme),
        Some(ModalKind::Approval) => approval::render(frame, app, theme),
        Some(ModalKind::Dialog(Dialog::Help)) => Some(help::render(frame, app, theme)),
        Some(ModalKind::Dialog(Dialog::ModelSelector)) => {
            Some(model_selector::render(frame, app, theme))
        }
        Some(ModalKind::Dialog(Dialog::FolderPicker)) => folder_picker::render(frame, app, theme),
        Some(ModalKind::Dialog(Dialog::ProjectInfo)) => project_info::render(frame, app, theme),
        Some(ModalKind::Dialog(Dialog::Form)) => form::render(frame, app, theme),
        Some(ModalKind::Dialog(Dialog::Context)) => Some(context::render(frame, app, theme)),
        Some(ModalKind::Dialog(Dialog::MergeEntry)) => Some(merge_entry::render(frame, app, theme)),
        Some(ModalKind::Dialog(Dialog::Plan)) => Some(plan::render(frame, app, theme)),
        Some(ModalKind::Dialog(Dialog::Image)) => image::render(frame, app, theme),
        Some(ModalKind::Dialog(Dialog::MemberCard)) => Some(member_card::render(frame, app, theme)),
    };
    #[cfg(test)]
    if area.is_some() || app.modal().is_some() {
        crate::golden_tests::note_overlay();
    }
    app.set_modal_area(area);
}

/// `modal` with the notification on screen, if any, as its status.
fn with_notice<'t>(modal: Modal<'t>, app: &App, theme: &Theme) -> Modal<'t> {
    match app.notification() {
        Some((text, kind)) => {
            let (icon, color) = notice_icon(*kind, theme);
            modal.status(format!("{icon} {text}"), color)
        }
        None => modal,
    }
}
