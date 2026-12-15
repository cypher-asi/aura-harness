//! Editing a queued message in the input, and keeping its image previews
//! under the text that will run.

use super::kept::{kept_of, KeptAttachment};
use super::{Draft, PendingRename, QueueEdit, MAX_PENDING_RENAMES};
use crate::app::image_preview::ImagePreview;
use crate::app::images::{sent_views, QueuedAttachments};
use crate::app::{App, NotificationType};
use crate::events::{Attachment, UiEvent};
use std::sync::Arc;

impl App {
    /// Load the text of queued message `id` into the input for editing,
    /// keeping what was typed there for afterwards.
    pub(crate) fn start_queue_edit(&mut self, id: u64) {
        let Some(item) = self.queue().iter().find(|item| item.id == id) else {
            return;
        };
        if !item.editable {
            self.notifications.show(Some((
                "Only queued messages can be edited".to_string(),
                NotificationType::Warning,
            )));
            return;
        }
        let text = item.text.clone();
        self.cancel_queue_edit();
        let key = self.queued_previews_key(id, &text);
        let queued = self.chat.queued_images.iter().find(|q| q.text == key);
        let kept = kept_of(&text, queued);
        let draft = self.take_draft(text);
        self.queue_panel.editing = Some(QueueEdit { id, draft, kept });
        self.queue_panel.selected = None;
        self.input.slash_dismissed = true;
    }

    /// Put `text` in the input and return what it held.
    pub(in crate::app) fn take_draft(&mut self, text: String) -> Draft {
        let text = std::mem::replace(&mut self.input.text, text);
        let cursor = std::mem::replace(&mut self.input.cursor_pos, self.input.text.len());
        let images = std::mem::take(&mut self.input.images);
        Draft {
            text,
            cursor,
            images,
        }
    }

    /// Put back the draft the edit set aside, dropping the edited text.
    pub(in crate::app) fn cancel_queue_edit(&mut self) {
        let Some(edit) = self.queue_panel.editing.take() else {
            return;
        };
        self.restore_draft(edit.draft);
    }

    pub(in crate::app) fn restore_draft(&mut self, draft: Draft) {
        self.input.text = draft.text;
        self.input.cursor_pos = draft.cursor.min(self.input.text.len());
        self.input.images = draft.images;
    }

    /// Give up on sending the edited text of a message that already ran:
    /// it goes into the input history, where Up finds it, and the draft
    /// set aside comes back.
    pub(in crate::app) fn drop_parked_edit(&mut self) {
        let Some(draft) = self.queue_panel.parked.take() else {
            return;
        };
        let edited = std::mem::take(&mut self.input.text);
        if !edited.trim().is_empty() {
            self.history().add(&edited);
        }
        self.restore_draft(draft);
    }

    /// Save the input back into the queued message being edited and put
    /// back the draft. A message that already left the queue can't take
    /// the text, so the text stays in the input to send as a new one and
    /// the draft waits until then.
    pub(super) fn finish_queue_edit(&mut self) {
        if self.input.text.trim().is_empty() {
            self.notifications.show(Some((
                "A queued message can't be empty; Esc cancels the edit".to_string(),
                NotificationType::Warning,
            )));
            return;
        }
        let Some(edit) = self.queue_panel.editing.take() else {
            return;
        };
        if !self.queue().iter().any(|item| item.id == edit.id) {
            self.queue_panel.parked = Some(edit.draft);
            self.notifications.show(Some((
                "That message already left the queue; Enter sends this as a new one, \
                 then your draft comes back (Esc brings it back now)"
                    .to_string(),
                NotificationType::Warning,
            )));
            return;
        };
        let text = std::mem::take(&mut self.input.text);
        let (attachments, previews) = self.take_images(&text);
        if let Some(item) = self.hud.queue.iter_mut().find(|item| item.id == edit.id) {
            let old = std::mem::replace(&mut item.text, text.clone());
            self.note_queued_rename(edit.id, old, &text);
        }
        let added = (&attachments[..], previews);
        self.keep_edited_attachments(edit.id, (&text, &edit.kept), added);
        self.restore_draft(edit.draft);
        self.send_queue_event(UiEvent::EditQueued {
            agent_id: self.active_agent_id.clone(),
            id: edit.id,
            text,
            attachments,
        });
    }

    /// The text the previews of queued message `id`, reading `text`, are
    /// kept under: the text before an edit the event loop has not
    /// confirmed yet, else `text`.
    fn queued_previews_key(&self, id: u64, text: &str) -> String {
        let agent_id = &self.active_agent_id;
        (self.queue_panel.renames.iter())
            .find(|r| r.id == id && &r.agent_id == agent_id)
            .map_or_else(|| text.to_string(), |rename| rename.old.clone())
    }

    /// What queued message `id` shows once it runs, after an edit to
    /// `text`: the attachments it `kept` whose chip `text` still names,
    /// then those `added`, with their previews, still sending.
    fn keep_edited_attachments(
        &mut self,
        id: u64,
        (text, kept): (&str, &[KeptAttachment]),
        (added, previews): (&[Attachment], Vec<Arc<ImagePreview>>),
    ) {
        let key = self.queued_previews_key(id, text);
        let views = sent_views(added);
        let found = (self.chat.queued_images.iter_mut()).find(|queued| queued.text == key);
        let Some(queued) = found else {
            // Nothing was kept for it: only what the edit added shows.
            self.queue_attachments(QueuedAttachments {
                text: key,
                previews,
                views,
            });
            return;
        };
        queued
            .views
            .retain(|view| view.label == 0 || text.contains(&view.kind.chip(view.label)));
        queued.views.extend(views);
        let kept = (kept.iter())
            .filter(|kept| text.contains(&kept.chip()))
            .filter_map(|kept| kept.preview.clone());
        let kept: Vec<_> = kept.collect();
        // Previews the message had with no chip read from its views stay.
        if !kept.is_empty() || !previews.is_empty() {
            queued.previews = kept.into_iter().chain(previews).collect();
        }
    }

    /// Remember that entry `id` was edited from `old` to `new`, for when
    /// the event loop confirms it. A second edit before that keeps the
    /// first one's old text, which is what the previews are under.
    pub(super) fn note_queued_rename(&mut self, id: u64, old: String, new: &str) {
        let agent_id = &self.active_agent_id;
        let renames = &mut self.queue_panel.renames;
        if let Some(rename) = renames
            .iter_mut()
            .find(|r| r.id == id && &r.agent_id == agent_id)
        {
            new.clone_into(&mut rename.new);
            return;
        }
        renames.push(PendingRename {
            agent_id: agent_id.clone(),
            id,
            old,
            new: new.to_string(),
        });
        if renames.len() > MAX_PENDING_RENAMES {
            renames.remove(0);
        }
    }

    /// Keep the previews of a queued message under its new text, so the
    /// chat still finds them when the message runs.
    pub(super) fn rename_queued_previews(&mut self, old: &str, new: &str) {
        if let Some(entry) = self
            .chat
            .queued_images
            .iter_mut()
            .find(|queued| queued.text == old)
        {
            new.clone_into(&mut entry.text);
        }
    }

    /// Drop the previews of queued message `id`, shown as `text`, that
    /// will never run. An unconfirmed edit means they are still under the
    /// text before it.
    pub(super) fn forget_queued_previews_of(&mut self, id: u64, text: &str) {
        let agent_id = &self.active_agent_id;
        let pending = self
            .queue_panel
            .renames
            .iter()
            .position(|r| r.id == id && &r.agent_id == agent_id);
        let text = match pending {
            Some(at) => self.queue_panel.renames.remove(at).old,
            None => text.to_string(),
        };
        if let Some(at) = self.chat.queued_images.iter().position(|q| q.text == text) {
            self.chat.queued_images.remove(at);
        }
    }
}
