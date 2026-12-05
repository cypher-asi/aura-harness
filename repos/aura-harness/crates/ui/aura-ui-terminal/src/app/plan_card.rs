//! The plan a plan card in the chat opens, in the plan dialog over the
//! screen ([`Dialog::Plan`]).
//!
//! A plan saved on this computer, inside the sandbox, is read from its
//! file, so its to-dos stand as they do now. Any other (a cloud agent's,
//! or one still being written) is read from the `create_plan` call that
//! wrote it ([`PlanDoc::from_call`]). While the dialog is open, a change
//! to the call, such as the plan being saved, reads it again.
//!
//! A card's chevron folds and unfolds it instead. The user's choice is
//! kept by card, so it outlasts a newer plan, which would otherwise fold
//! it (`renderer::chat_lines::plan_card_open`).

use super::modal::Dialog;
use super::plan_doc::PlanDoc;
use super::tool_view::plan_file;
use super::App;
use crate::components::{Activity, Message, PlanCard, FOLD_COLUMNS};

/// The plan the plan dialog shows, and the card it came from.
#[derive(Debug)]
pub(crate) struct PlanModal {
    /// The id of the card's `create_plan` step message
    message: u64,
    /// That message's version when the plan was read
    version: (u64, u64),
    doc: Box<PlanDoc>,
}

impl App {
    /// Open the plan of the plan card that is chat message `id` in the
    /// plan dialog. Returns whether there was such a card.
    pub(crate) fn open_plan_card(&mut self, id: u64) -> bool {
        let Some((version, doc)) = self.plan_card_doc(id) else {
            return false;
        };
        self.open_dialog(Dialog::Plan);
        self.modals.plan = Some(PlanModal {
            message: id,
            version,
            doc: Box::new(doc),
        });
        true
    }

    /// Fold the plan card that is chat message `id` when it shows open,
    /// else open it, and keep that as the user's choice. Returns whether
    /// there was such a card.
    pub(crate) fn toggle_plan_card(&mut self, id: u64) -> bool {
        let Some(open) = self.chat.chat_lines.plan_open_of(id) else {
            return false;
        };
        self.chat.plan_open.insert(id, !open);
        self.ticks.redraw = true;
        true
    }

    /// Whether screen column `column` is on a plan card's chevron: the
    /// card's last [`FOLD_COLUMNS`], as wide as the chat's text.
    pub(super) fn on_plan_fold(&self, column: u16) -> bool {
        self.areas.chat_text.is_some_and(|area| {
            let right = area.x.saturating_add(area.width);
            usize::from(right.saturating_sub(column)) <= FOLD_COLUMNS
        })
    }

    /// The plan of the plan card that is chat message `id`, and the
    /// message's version, from its saved file when this computer has it,
    /// else from the call.
    fn plan_card_doc(&self, id: u64) -> Option<((u64, u64), PlanDoc)> {
        let message = self.messages.iter().find(|m| m.version().0 == id)?;
        let Some(Activity::Tool(step)) = message.activity_step() else {
            return None;
        };
        PlanCard::of(step)?;
        let root = self.sandbox.root();
        let saved = (!self.sandbox.is_remote())
            .then(|| plan_file(step, root))
            .flatten()
            .and_then(|file| PlanDoc::load(&file, root).ok());
        let doc = saved.unwrap_or_else(|| PlanDoc::from_call(&step.args));
        Some((message.version(), doc))
    }

    /// The plan the plan dialog shows, read again first when its card
    /// changed since it was read.
    pub(crate) fn plan_dialog_doc(&mut self) -> Option<&mut PlanDoc> {
        let (message, version) =
            (self.modals.plan.as_ref()).map(|plan| (plan.message, plan.version))?;
        let now = (self.messages.iter())
            .find(|m| m.version().0 == message)
            .map(Message::version);
        if now.is_some_and(|now| now != version) {
            if let Some((version, doc)) = self.plan_card_doc(message) {
                self.modals.plan = Some(PlanModal {
                    message,
                    version,
                    doc: Box::new(doc),
                });
            }
        }
        self.modals.plan.as_mut().map(|plan| plan.doc.as_mut())
    }
}
