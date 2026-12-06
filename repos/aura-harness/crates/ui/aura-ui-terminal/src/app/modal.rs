//! The dialog open over the screen, and the approval that stands over it.
//!
//! What the chat is doing (idle, at work, waiting on an approval, or
//! asking for a sign-in on the input line) is kept apart from the dialog,
//! in `App::chat_state`. A turn that starts, ends or asks for approval
//! leaves an open dialog alone, and closing a dialog goes back to whatever
//! the chat is doing. An approval that arrives while a dialog is open
//! stands over it; once it is answered, the dialog is back.
//!
//! What stands on top, the [`ModalKind`], takes keys, pastes and the
//! pointer before anything under it. Esc backs out of it, and so does a
//! press off its box: the approval is denied, the channel form cancelled,
//! the folder browser cancelled (back to the channel form, when the form
//! opened it), any other dialog closed. A dialog with a close button on
//! its border ([`crate::components::Modal::closable`]) closes on a press
//! on it, and lights while the pointer is on it.

use super::wheel_views::{wheeled, WheelList};
use super::{contains, App, AppState};
use crate::components::ModalArea;
use crossterm::event::{KeyCode, KeyEvent, MouseEvent, MouseEventKind};

/// Lines the help dialog scrolls by for a notch of the wheel.
const WHEEL_LINES: usize = 3;

/// [`WHEEL_LINES`] as a signed step, for the pickers' lists.
#[allow(clippy::cast_possible_wrap)] // 3 fits
const WHEEL_DELTA: isize = WHEEL_LINES as isize;

/// Lines it scrolls by for PgUp and PgDn.
const PAGE_LINES: usize = 10;

/// A dialog over the screen.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Dialog {
    /// The commands and keys, `/help`
    Help,
    /// Picking a model, for the session or a benchmark row
    ModelSelector,
    /// Picking a new project's folder
    FolderPicker,
    /// A project's details
    ProjectInfo,
    /// Making or changing something (`form_modal`)
    Form,
    /// What fills the context window, `/context` or the footer's ring
    Context,
    /// A plan the chat's plan card opened
    Plan,
    /// A QUEUE entry's details, opened by a click on its branch
    MergeEntry,
    /// An image of the chat at full size, with the chat's others a Left
    /// or Right away (`images/viewer.rs`)
    Image,
    /// A channel member's card, opened by a click on its name in MEMBERS
    /// (`apps::channels::member_card`)
    MemberCard,
}

impl Dialog {
    /// Every dialog, for the tests that go through them all: a dialog
    /// added belongs here.
    #[cfg(test)]
    pub(crate) const ALL: [Self; 10] = [
        Self::Help,
        Self::ModelSelector,
        Self::FolderPicker,
        Self::ProjectInfo,
        Self::Form,
        Self::Context,
        Self::Plan,
        Self::MergeEntry,
        Self::Image,
        Self::MemberCard,
    ];
}

impl Dialog {
    /// What [`App::state`] says while this dialog is on top.
    const fn state(self) -> AppState {
        match self {
            Self::Help => AppState::ShowingHelp,
            Self::ModelSelector => AppState::SelectingModel,
            Self::FolderPicker => AppState::SelectingFolder,
            Self::ProjectInfo => AppState::ShowingProjectInfo,
            Self::Form => AppState::Form,
            Self::Context => AppState::ShowingContext,
            Self::Plan => AppState::ShowingPlan,
            Self::MergeEntry => AppState::ShowingMergeEntry,
            Self::Image => AppState::ShowingImage,
            Self::MemberCard => AppState::ShowingMemberCard,
        }
    }
}

/// What stands over the screen.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ModalKind {
    /// The power menu, or the stop it started, over everything
    Power,
    /// A tool call waiting for the user's answer, over any dialog
    Approval,
    Dialog(Dialog),
}

/// The dialog open over the screen, the modal on top as last drawn, and
/// the scroll of a dialog that reads as a document.
#[derive(Debug, Default)]
pub(crate) struct ModalLayer {
    /// The dialog open, under an approval or not
    dialog: Option<Dialog>,
    /// Where the modal on top was drawn, for the pointer
    area: Option<ModalArea>,
    /// The first line shown of the help or plan dialog
    help_scroll: usize,
    /// Whether the pointer is on the dialog's close button
    close_lit: bool,
    /// The plan the plan dialog shows
    pub(super) plan: Option<super::plan_card::PlanModal>,
    /// The image viewer's gallery, while it is open
    pub(in crate::app) gallery: Option<super::images::Gallery>,
    /// The id of the channel member whose card the member card dialog
    /// shows, so it stays on that member as the list changes
    pub(in crate::app) member_card: Option<String>,
}

impl App {
    /// What the app is doing: the dialog on top's state, unless an
    /// approval stands over it, else the chat's.
    #[must_use]
    pub const fn state(&self) -> AppState {
        match (self.chat_state, self.modals.dialog) {
            (AppState::AwaitingApproval, _) | (_, None) => self.chat_state,
            (_, Some(dialog)) => dialog.state(),
        }
    }

    /// What stands over the screen, taking keys and the pointer first.
    #[must_use]
    pub const fn modal(&self) -> Option<ModalKind> {
        if self.power.stage.is_some() {
            return Some(ModalKind::Power);
        }
        if matches!(self.chat_state, AppState::AwaitingApproval) {
            return Some(ModalKind::Approval);
        }
        match self.modals.dialog {
            Some(dialog) => Some(ModalKind::Dialog(dialog)),
            None => None,
        }
    }

    /// The open dialog, under an approval or not.
    #[must_use]
    pub const fn dialog(&self) -> Option<Dialog> {
        self.modals.dialog
    }

    /// Record where the modal on top was drawn this frame, `None` when
    /// none was.
    pub(crate) const fn set_modal_area(&mut self, area: Option<ModalArea>) {
        self.modals.area = area;
    }

    /// Where the modal on top was last drawn.
    #[cfg(test)]
    pub(crate) const fn modal_area(&self) -> Option<ModalArea> {
        self.modals.area
    }

    /// The box of the modal on top, as last drawn.
    pub(crate) fn modal_frame(&self) -> Option<ratatui::layout::Rect> {
        self.modals.area.map(|area| area.frame)
    }

    /// Whether the pointer is on the close button of the dialog on top.
    pub(crate) const fn modal_close_lit(&self) -> bool {
        self.modals.close_lit
    }

    /// The first line of the help or plan dialog to show.
    pub(crate) const fn help_scroll(&self) -> usize {
        self.modals.help_scroll
    }

    /// Keep the help or plan dialog's first line where it was drawn from,
    /// inside it.
    pub(crate) const fn set_help_scroll(&mut self, first: usize) {
        self.modals.help_scroll = first;
    }

    /// Show `dialog` in place of the one open, keeping what that one was
    /// editing. The channel form uses this so the folder browser can sit
    /// over it: [`Self::open_dialog`] would drop the form.
    pub(super) fn replace_dialog(&mut self, dialog: Dialog) {
        self.modals.dialog = Some(dialog);
        self.modals.help_scroll = 0;
        self.modals.close_lit = false;
        self.modals.area = None;
        self.release_pointer();
        self.clear_selection();
    }

    /// Open `dialog` over the screen, in place of another one open. What
    /// the pointer held underneath is let go, and the selection cleared.
    pub(super) fn open_dialog(&mut self, dialog: Dialog) {
        if self.modals.dialog != Some(dialog) {
            self.close_dialog();
        }
        self.modals.dialog = Some(dialog);
        self.modals.help_scroll = 0;
        self.modals.close_lit = false;
        // A picker opens on its highlight, wherever the wheel left the last.
        self.panels.wheel.release(WheelList::ModelPicker);
        self.panels.wheel.release(WheelList::FolderPicker);
        self.release_pointer();
        self.clear_selection();
    }

    /// The wheel over a picker scrolls its list [`WHEEL_LINES`] rows down,
    /// or up, and leaves its highlight where it is, as over the panels'
    /// lists (see `wheel_views`). A key or a click moves it as before.
    fn wheel_picker(&mut self, dialog: Dialog, down: bool) {
        let delta = if down { WHEEL_DELTA } else { -WHEEL_DELTA };
        let list = match dialog {
            Dialog::ModelSelector => {
                let picker = &mut self.account.model_picker;
                picker.set_scroll(wheeled(picker.scroll(), delta));
                WheelList::ModelPicker
            }
            Dialog::FolderPicker => {
                let Some(picker) = self.project_list.folder_picker.as_mut() else {
                    return;
                };
                picker.set_scroll(wheeled(picker.scroll(), delta));
                WheelList::FolderPicker
            }
            Dialog::Help
            | Dialog::ProjectInfo
            | Dialog::Form
            | Dialog::Context
            | Dialog::Plan
            | Dialog::MergeEntry
            | Dialog::MemberCard
            | Dialog::Image => return,
        };
        self.panels.wheel.detach(list);
    }

    /// Close the open dialog, dropping what it was editing. The chat is
    /// back as it is now, or the approval that stood over the dialog.
    pub(super) fn close_dialog(&mut self) {
        match self.modals.dialog.take() {
            Some(Dialog::FolderPicker) => self.project_list.folder_picker = None,
            Some(Dialog::ProjectInfo) => self.project_list.project_info = None,
            Some(Dialog::Form) => self.form = None,
            Some(Dialog::Plan) => self.modals.plan = None,
            Some(Dialog::MergeEntry) => self.drop_entry_modal(),
            Some(Dialog::Image) => self.modals.gallery = None,
            Some(Dialog::MemberCard) => self.modals.member_card = None,
            Some(Dialog::Help | Dialog::ModelSelector | Dialog::Context) | None => {}
        }
        self.modals.area = None;
        self.modals.close_lit = false;
    }

    /// Let go of what the pointer held under a modal: the highlight under
    /// it, the context menu and any press.
    pub(super) fn release_pointer(&mut self) {
        self.hover = None;
        self.context_menu = None;
        self.project_list.project_press = None;
        self.select.scrollbar_grab = None;
        self.drop_queue_press();
        self.drop_todo_drawer_hover();
        self.drop_plan_bar_hover();
    }

    /// A field's text menu over the channel form takes the pointer first,
    /// and stays open while the pointer is off it. Returns whether it
    /// took the event.
    fn form_menu_mouse(&mut self, mouse: MouseEvent) -> bool {
        if !self.menu_over_form() {
            return false;
        }
        let taken = self.context_menu_mouse(mouse.kind, mouse.column, mouse.row);
        taken || self.context_menu.is_some()
    }

    /// Esc, or a press off the modal on top: the approval is denied, the
    /// folder browser cancelled (back to the channel form, when the form
    /// opened it), any other dialog closed.
    pub(super) fn dismiss_modal(&mut self) {
        match self.modal() {
            Some(ModalKind::Power) => self.dismiss_power(),
            Some(ModalKind::Approval) => self.deny_approval(),
            Some(ModalKind::Dialog(Dialog::FolderPicker)) => self.cancel_folder_picker(),
            Some(ModalKind::Dialog(_)) => self.close_dialog(),
            None => {}
        }
    }

    /// A key while the help or plan dialog is on top: the arrows, the
    /// page keys, Home and End scroll it, and any other key closes it.
    pub(super) fn help_key(&mut self, key: KeyEvent) {
        let scroll = &mut self.modals.help_scroll;
        match key.code {
            KeyCode::Up | KeyCode::Char('k') => *scroll = scroll.saturating_sub(1),
            KeyCode::Down | KeyCode::Char('j') => *scroll = scroll.saturating_add(1),
            KeyCode::PageUp => *scroll = scroll.saturating_sub(PAGE_LINES),
            KeyCode::PageDown => *scroll = scroll.saturating_add(PAGE_LINES),
            KeyCode::Home => *scroll = 0,
            KeyCode::End => *scroll = usize::MAX,
            _ => self.close_dialog(),
        }
    }

    /// A pointer event while `modal` is on top. A press off its box backs
    /// out of it as Esc does; inside it, a press picks a model and the
    /// wheel moves through a list.
    pub(super) fn modal_mouse(&mut self, modal: ModalKind, mouse: MouseEvent) {
        if self.form_menu_mouse(mouse) {
            return;
        }
        self.release_pointer();
        if modal == ModalKind::Power {
            self.power_mouse(mouse);
            return;
        }
        let area = self.modals.area;
        let on_close = area.and_then(|area| area.close);
        let on_close = contains(on_close, mouse.column, mouse.row);
        self.modals.close_lit = on_close;
        if on_close {
            if matches!(mouse.kind, MouseEventKind::Down(_)) {
                self.dismiss_modal();
            }
            return;
        }
        if modal == ModalKind::Dialog(Dialog::Form) && self.form_dialog_mouse(mouse) {
            return;
        }
        let inside = area.is_some_and(|area| contains(Some(area.frame), mouse.column, mouse.row));
        let pressed = matches!(mouse.kind, MouseEventKind::Down(_));
        if modal == ModalKind::Dialog(Dialog::Image) && (inside || !pressed) {
            // Its buttons light, or go dark once the pointer leaves them.
            self.image_viewer_mouse(mouse);
            return;
        }
        if !inside {
            if pressed {
                self.dismiss_modal();
            }
            return;
        }
        let ModalKind::Dialog(dialog) = modal else {
            return;
        };
        if dialog == Dialog::MergeEntry && self.entry_modal_mouse(mouse) {
            return;
        }
        let down = match mouse.kind {
            MouseEventKind::ScrollUp => false,
            MouseEventKind::ScrollDown => true,
            kind => {
                if dialog == Dialog::ModelSelector {
                    self.model_selector_click(kind, mouse.row);
                }
                return;
            }
        };
        self.wheel_dialog(dialog, down);
    }

    /// A notch of the wheel over `dialog`, `down` or up: the help, the
    /// plan, a merge's details and a member's card scroll, the pickers move through their lists.
    fn wheel_dialog(&mut self, dialog: Dialog, down: bool) {
        match dialog {
            Dialog::Help | Dialog::Plan | Dialog::MergeEntry | Dialog::MemberCard => {
                let scroll = &mut self.modals.help_scroll;
                *scroll = if down {
                    scroll.saturating_add(WHEEL_LINES)
                } else {
                    scroll.saturating_sub(WHEEL_LINES)
                };
            }
            Dialog::ModelSelector | Dialog::FolderPicker => self.wheel_picker(dialog, down),
            Dialog::ProjectInfo | Dialog::Form | Dialog::Context | Dialog::Image => {}
        }
    }
}
