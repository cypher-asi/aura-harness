use super::*;
impl App {
    pub(super) fn composer(&mut self, save: bool) {
        if self.conflicts.contains(&self.agent) {
            return;
        }
        if !save && self.navigate_command() {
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

impl App {
    fn navigate_command(&mut self) -> bool {
        let word = self.value(Field::Composer).trim().to_ascii_lowercase();
        if word == "/plan"
            && self
                .account
                .channels
                .iter()
                .any(|c| c.coordinator_id == self.agent)
        {
            self.edit(Field::Composer, "/plan ".into());
            self.notice = "Type what you want the coordinator to plan.".into();
            return true;
        }
        let (screen, tab) = match word.as_str() {
            "/help" | "/?" | "/attach" => (Screen::Tools, None),
            "/channels" => (Screen::Channels, None),
            "/chats" | "/agents" => (Screen::Chats, None),
            "/model" => (Screen::Models, None),
            "/thinking" => (Screen::Thinking, None),
            "/status" | "/s" | "/settings" => (Screen::Settings, Some(Tab::Info)),
            "/context" | "/ctx" | "/cost" | "/usage" => (Screen::Settings, Some(Tab::Usage)),
            "/todos" | "/todo" => (Screen::Settings, Some(Tab::Tasks)),
            "/members" => (Screen::Settings, Some(Tab::Members)),
            "/history" | "/h" => (Screen::History, None),
            _ => return false,
        };
        self.send_after_save = None;
        self.edit(Field::Composer, String::new());
        self.show(screen);
        if let Some(tab) = tab {
            self.tab = tab;
        }
        true
    }
}
