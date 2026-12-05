//! A click on a queued entry's text opens all of it: an inbox message's
//! thread when the inbox holds it, else the entry's text as a document
//! over the chat (Esc closes it).

use super::super::file_view::FileView;
use super::super::{App, DetailView};
use aura_ui::inbox;
use std::path::PathBuf;

impl App {
    /// Open queued entry `id` in full.
    pub(in crate::app) fn open_queued(&mut self, id: u64) {
        let Some(item) = self.queue().iter().find(|item| item.id == id) else {
            return;
        };
        let text = item.text.clone();
        if let Some((thread, message)) = self.queued_mail(&text) {
            self.open_thread(thread, Some(message));
            return;
        }
        let title = inbox::fold(&text).map_or_else(
            || format!("Queued #{id}"),
            |folded| folded.summary.to_string(),
        );
        let view = FileView::document(&PathBuf::from(format!("queued-{id}")), title, text);
        self.open_detail(DetailView::File(Box::new(view)));
    }

    /// The thread and message of the inbox mail `text` came from, when
    /// the inbox holds it: the message whose text the entry carries.
    fn queued_mail(&self, text: &str) -> Option<(String, u64)> {
        inbox::fold(text)?;
        self.inbox
            .messages
            .iter()
            .rev()
            .find(|mail| !mail.text.trim().is_empty() && text.contains(mail.text.trim()))
            .map(|mail| (mail.thread_id.clone(), mail.id))
    }
}
