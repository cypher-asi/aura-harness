use crate::{App, Field, Tap};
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
            .map_or(&[][..], |d| d.uploads.as_slice())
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
impl App {
    pub(crate) fn phone_action(&mut self, tap: Tap) {
        match tap {
            Tap::Screen(screen) => self.show(screen),
            Tap::Tab(tab) => {
                self.tab = tab;
                self.scroll = 0.;
            }
            Tap::Channel(id) => self.open_channel(id),
            Tap::EditQueued(id, text) => {
                self.queue_edit = (id, text);
                self.show(Screen::EditQueue);
            }
            Tap::Queue(id, change) => {
                self.submit(Action::Queue { id, change });
                self.show(Screen::Tools);
            }
            Tap::Link(url) => self.notice = url,
            Tap::Insert(value) => {
                self.show(Screen::Chat);
                self.edit(Field::Composer, value);
                self.field = Some(Field::Composer);
            }
            Tap::Attach => {
                self.notice = "Choose a photo or file, or drop a file onto the preview.".into();
            }
            Tap::RemoveUpload(i) => {
                self.remove_upload(i);
            }
            Tap::Select(id) => {
                self.show(Screen::Chat);
                self.agent = id;
                self.list = false;
                self.scroll = 0.;
                self.submit(Action::Open);
            }
            _ => {}
        }
    }
}
