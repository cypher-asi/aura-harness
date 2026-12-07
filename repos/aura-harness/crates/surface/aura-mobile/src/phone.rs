use crate::App;
use aura_client::Action;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Screen {
    Channels,
    Chat,
    Chats,
    Settings,
    Tools,
    EditQueue,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tab {
    Members,
    Queue,
    Tasks,
    Info,
    History,
}

impl App {
    pub(crate) fn show(&mut self, screen: Screen) {
        self.screen = screen;
        self.scroll = 0.;
        self.field = None;
    }
    pub(crate) fn open_channel(&mut self, id: String) {
        let Some(c) = self.account.channels.iter().find(|c| c.id == id) else {
            return;
        };
        self.agent = c.coordinator_id.clone();
        self.channel = id.clone();
        self.tab = Tab::Members;
        self.show(Screen::Chat);
        self.submit(Action::OpenChannel { channel: id });
    }
}
impl App {
    pub fn attach(&mut self, name: &str, mime: &str, bytes: &[u8]) {
        if !self.signed_in
            || self.agent.is_empty()
            || self
                .pending
                .as_ref()
                .is_some_and(|(c, _)| matches!(c.action, Action::Send { .. }))
        {
            return;
        }
        let mut files = self.files().to_vec();
        files.push(aura_client::Upload::new(name, mime, bytes));
        if let Err(e) = aura_client::attachments(&files) {
            self.notice = e.to_string();
        } else {
            self.set_files(files);
            self.notice.clear();
        }
    }
}

impl App {
    pub(crate) fn files(&self) -> &[aura_client::Upload] {
        self.edits
            .get(&self.agent)
            .or_else(|| self.account.agents.get(&self.agent).map(|c| &c.draft))
            .map(|d| d.uploads.as_slice())
            .unwrap_or_default()
    }
    fn set_files(&mut self, files: Vec<aura_client::Upload>) {
        self.edit(
            crate::Field::Composer,
            self.value(crate::Field::Composer).into(),
        );
        if let Some(d) = self.edits.get_mut(&self.agent) {
            d.uploads = files;
        }
    }
    pub(crate) fn remove_upload(&mut self, i: usize) {
        let mut files = self.files().to_vec();
        if i < files.len() {
            files.remove(i);
            self.set_files(files);
        }
    }
}
