use super::*;
impl App {
    pub(super) fn composer(&mut self, save: bool) {
        if self.conflicts.contains(&self.agent) {
            return;
        }
        if let Some((pending, _)) = &self.pending {
            if pending.agent == self.agent {
                if !save && matches!(pending.action, Action::SaveDraft { .. }) {
                    self.send_after_save = Some((
                        self.agent.clone(),
                        self.value(Field::Composer).to_owned(),
                        self.files().to_vec(),
                    ));
                }
                // Reuse the request ID after a lost response. A pending autosave
                // must complete before a send can consume its draft version.
                let _ = self.worker.send.send(Work::Act(pending.clone()));
                self.notice = "Waiting for the account to confirm the previous change.".into();
            }
            return;
        }
        self.save_at.remove(&self.agent);
        let text = self.value(Field::Composer).to_owned();
        let draft = self
            .edits
            .get(&self.agent)
            .or_else(|| self.account.agents.get(&self.agent).map(|c| &c.draft));
        let version = draft.map_or(0, |d| d.version);
        let uploads = self.files().to_vec();
        if save {
            self.submit(Action::SaveDraft {
                text,
                version,
                uploads,
            });
        } else if !text.trim().is_empty() || !uploads.is_empty() {
            self.submit(Action::Send {
                uploads,
                text,
                draft_version: version,
            });
        }
    }
}
