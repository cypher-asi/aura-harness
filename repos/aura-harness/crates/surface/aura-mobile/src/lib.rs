//! One Rust application for the desktop window, compact preview and iPhone.
//!
//! Layer: surface
mod composer;
mod demo;
mod phone;
pub use phone::{Screen, Tab};
#[cfg(not(target_os = "ios"))]
pub mod desktop;
#[cfg(test)]
mod tests;
pub mod view;
mod worker;

use aura_client::{Account, Action, Command, Draft};
use std::{
    collections::{BTreeMap, BTreeSet},
    time::{Duration, Instant},
};
use uuid::Uuid;
use worker::{Update, Work, Worker};
use zeroize::Zeroizing;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Field {
    Search,
    QueueEdit,
    Origin,
    Email,
    Password,
    Composer,
}
#[derive(Clone)]
pub enum Tap {
    Field(Field),
    Connect,
    ChangeService,
    Login,
    Logout,
    Send,
    Save,
    UseShared,
    KeepEdit,
    Cancel,
    Select(String),
    Respond(String, bool),
    List,
    Screen(Screen),
    Channel(String),
    Tab(Tab),
    Attach,
    EditQueued(u64, String),
    Queue(u64, aura_client::QueueChange),
    Insert(String),
    Link(String),
    RemoveUpload(usize),
    Work,
    Preview,
    Place(aura_client::Location),
}

pub struct App {
    worker: Worker,
    demo: bool,
    local_key: Option<String>,
    request_local: bool,
    pub origin: String,
    pub email: String,
    search: String,
    queue_edit: (u64, String),
    password: Zeroizing<String>,
    pub field: Option<Field>,
    pub signed_in: bool,
    pub connected: bool,
    pub account: Account,
    pub agent: String,
    pub screen: Screen,
    pub channel: String,
    pub tab: Tab,

    pub notice: String,
    edits: BTreeMap<String, Draft>,
    pending: Option<(Command, String)>,
    conflicts: BTreeSet<String>,
    send_after_save: Option<(String, String, Vec<aura_client::Upload>)>,
    save_at: BTreeMap<String, Instant>,
    retry_at: Option<Instant>,
    pub compact: bool,
    pub list: bool,
    pub work: bool,
    pub scroll: f32,
}

impl App {
    pub fn new(origin: String, compact: bool) -> Self {
        let worker = Worker::new();
        if !origin.is_empty() {
            let _ = worker.send.send(Work::Connect(origin.clone()));
        }
        Self {
            worker,
            demo: false,
            local_key: None,
            request_local: false,
            origin,
            email: String::new(),
            search: String::new(),
            queue_edit: Default::default(),
            password: Default::default(),
            field: None,
            signed_in: false,
            connected: false,
            account: Account::default(),
            agent: String::new(),
            screen: Screen::Channels,
            channel: String::new(),
            tab: Tab::Members,
            notice: String::new(),
            edits: BTreeMap::new(),
            pending: None,
            conflicts: BTreeSet::new(),
            send_after_save: None,
            save_at: BTreeMap::new(),
            retry_at: None,
            compact,
            list: false,
            work: false,
            scroll: 0.0,
        }
    }

    pub fn preview() -> Self {
        let mut app = Self::new(String::new(), true);
        app.demo = true;
        app.connected = true;
        app.signed_in = true;
        app.account = demo::account();
        app.agent.clone_from(&app.account.coordinator);
        app
    }

    pub fn poll(&mut self) -> bool {
        let mut changed = false;
        while let Ok(update) = self.worker.receive.try_recv() {
            changed = true;
            match update {
                Update::Connected => {
                    self.signed_in = true;
                    self.connected = true;
                    self.notice.clear();
                    self.field = None;
                }
                Update::SignedOut => {
                    self.signed_in = false;
                    self.connected = true;
                    self.agent.clear();
                    self.channel.clear();
                    self.search.clear();
                    self.screen = Screen::Channels;
                    self.account = Account::default();
                    self.pending = None;
                    self.edits.clear();
                    self.conflicts.clear();
                    self.send_after_save = None;
                    self.save_at.clear();
                    self.retry_at = None;
                    self.field = Some(Field::Email);
                    self.notice.clear();
                }
                Update::State(s) => {
                    self.account = s.account;
                    if !self.account.agents.contains_key(&self.agent)
                        && !self.account.channels.iter().any(|c| {
                            c.coordinator_id == self.agent
                                || c.members.iter().any(|m| m.id == self.agent)
                        })
                    {
                        self.agent.clone_from(&self.account.coordinator);
                    }
                }
                Update::Accepted(id) => self.accepted(id),
                Update::Conflict(cmd) => self.conflict(&cmd),
                Update::Failed(id, retry, why) => self.failed(id, retry, why),
                Update::Error(e) => {
                    self.notice = e;
                }
            }
        }
        if self.request_local && !self.account.coordinator.is_empty() {
            self.request_local = false;
            self.activate(Tap::Place(aura_client::Location::Local));
        }
        self.flush(false);
        changed
    }

    fn failed(&mut self, id: Uuid, retry: bool, why: String) {
        self.notice = why;
        if self.pending.as_ref().is_some_and(|(c, _)| c.id == id) {
            if retry {
                self.retry_at = Some(Instant::now() + Duration::from_secs(4));
            } else {
                self.pending = None;
                self.send_after_save = None;
                self.retry_at = None;
            }
        }
    }

    fn accepted(&mut self, id: Uuid) {
        if !self.pending.as_ref().is_some_and(|(c, _)| c.id == id) {
            return;
        }
        self.retry_at = None;
        let Some((cmd, text)) = self.pending.take() else {
            return;
        };
        let (version, stored, sent_files, cleared) = match cmd.action {
            Action::SaveDraft {
                version,
                text,
                uploads,
            } => (version, text, uploads, false),
            Action::Send {
                draft_version,
                uploads,
                ..
            } => (draft_version, String::new(), uploads, true),
            _ => return,
        };
        let version = version.saturating_add(1);
        if let Some(chat) = self.account.agents.get_mut(&cmd.agent) {
            if chat.draft.version < version {
                chat.draft = Draft {
                    version,
                    text: stored,
                    uploads: if cleared { vec![] } else { sent_files.clone() },
                };
            }
        }
        if let Some(edit) = self.edits.get_mut(&cmd.agent) {
            if edit.text == text && edit.uploads == sent_files {
                self.edits.remove(&cmd.agent);
            } else {
                if cleared && edit.uploads == sent_files {
                    edit.uploads.clear();
                }
                edit.version = version;
            }
        }
        if let Some((agent, body, uploads)) = self.send_after_save.take() {
            if let Some(chat) = self.account.agents.get(&agent) {
                let current = self.edits.get(&agent).unwrap_or(&chat.draft);
                if current.text == body && current.uploads == uploads {
                    let version = current.version;
                    self.save_at.remove(&agent);

                    self.submit_for(
                        agent,
                        Action::Send {
                            text: body,
                            uploads,
                            draft_version: version,
                        },
                    );
                }
            }
        }
        self.notice.clear();
    }

    fn conflict(&mut self, cmd: &Command) {
        if self.pending.as_ref().is_some_and(|(c, _)| c.id == cmd.id) {
            self.pending = None;
            self.send_after_save = None;
            self.retry_at = None;
            self.conflicts.insert(cmd.agent.clone());
            self.save_at.remove(&cmd.agent);
            self.notice = "Review the shared draft and conversation before continuing.".into();
        } else {
            self.notice = "This action has already changed. Check the updated conversation.".into();
        }
    }

    /// Offer locally edited drafts to the account after typing pauses.
    pub fn flush(&mut self, immediately: bool) {
        if let Some((cmd, _)) = &self.pending {
            if self.retry_at.is_some_and(|t| t <= Instant::now()) {
                self.retry_at = None;
                let _ = self.worker.send.send(Work::Act(cmd.clone()));
            }
            return;
        }
        let agent = self
            .save_at
            .iter()
            .find(|(id, at)| {
                !self.conflicts.contains(*id) && (immediately || **at <= Instant::now())
            })
            .map(|(id, _)| id.clone());
        if let Some(id) = agent {
            self.save_at.remove(&id);
            if let Some(d) = self.edits.get(&id).cloned() {
                self.submit_for(
                    id,
                    Action::SaveDraft {
                        version: d.version,
                        text: d.text,
                        uploads: d.uploads,
                    },
                );
            }
        }
    }

    pub fn value(&self, field: Field) -> &str {
        match field {
            Field::Search => &self.search,
            Field::QueueEdit => &self.queue_edit.1,
            Field::Origin => &self.origin,
            Field::Email => &self.email,
            Field::Password => &self.password,
            Field::Composer => self
                .edits
                .get(&self.agent)
                .or_else(|| self.account.agents.get(&self.agent).map(|c| &c.draft))
                .map_or("", |d| &d.text),
        }
    }

    pub fn edit(&mut self, field: Field, text: String) {
        match field {
            Field::Search => {
                self.search = text;
                self.scroll = 0.;
            }
            Field::QueueEdit => self.queue_edit.1 = text,
            Field::Origin => self.origin = text,
            Field::Email => self.email = text,
            Field::Password => self.password = Zeroizing::new(text),
            Field::Composer => {
                self.save_at.insert(
                    self.agent.clone(),
                    Instant::now() + Duration::from_millis(700),
                );
                self.edits
                    .entry(self.agent.clone())
                    .or_insert_with(|| {
                        self.account
                            .agents
                            .get(&self.agent)
                            .map(|c| c.draft.clone())
                            .unwrap_or_default()
                    })
                    .text = text;
            }
        }
    }

    pub fn activate(&mut self, tap: Tap) {
        self.notice.clear();
        match tap {
            Tap::Field(f) => self.field = Some(f),
            Tap::ChangeService => self.change_service(),
            Tap::Connect => {
                let _ = self.worker.send.send(Work::Connect(self.origin.clone()));
            }
            Tap::Login => {
                self.notice = "Signing in…".into();
                let _ = self.worker.send.send(Work::Login(
                    self.email.clone(),
                    std::mem::take(&mut self.password),
                ));
            }
            Tap::Logout => {
                let _ = self.worker.send.send(Work::Logout);
            }
            Tap::Place(target) => self.place(target),
            Tap::Preview => {
                self.compact = !self.compact;
                self.list = false;
                self.field = None;
            }
            Tap::Work => {
                self.work = !self.work;
                self.list = false;
                self.scroll = 0.;
                self.field = None;
            }
            Tap::List => {
                self.work = false;
                self.list = !self.list;
                self.field = None;
            }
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
                self.notice = "Choose a photo or file, or drop a file onto the preview.".into()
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
            Tap::Cancel => self.submit(Action::Cancel),
            Tap::Respond(request, allow) => self.submit(Action::Respond { request, allow }),
            Tap::UseShared => {
                self.edits.remove(&self.agent);
                self.conflicts.remove(&self.agent);
                self.save_at.remove(&self.agent);
            }
            Tap::KeepEdit => self.keep_edit(),
            Tap::Save | Tap::Send => self.composer(matches!(tap, Tap::Save)),
        }
    }

    fn change_service(&mut self) {
        if !self.signed_in {
            self.connected = false;
            self.field = Some(Field::Origin);
            self.local_key = None;
            let _ = self.worker.send.send(Work::Disconnect);
        }
    }

    fn keep_edit(&mut self) {
        if let (Some(d), Some(chat)) = (
            self.edits.get_mut(&self.agent),
            self.account.agents.get(&self.agent),
        ) {
            d.version = chat.draft.version;
        }
        self.conflicts.remove(&self.agent);
        self.composer(true);
    }
    fn place(&mut self, target: aura_client::Location) {
        if let Some(proof) = &self.local_key {
            let cmd = Command {
                id: Uuid::new_v4(),
                agent: self.account.coordinator.clone(),
                action: Action::Place {
                    target,
                    proof: proof.clone(),
                },
            };
            let _ = self.worker.send.send(Work::Act(cmd));
        }
    }
    fn submit(&mut self, action: Action) {
        self.submit_for(self.agent.clone(), action);
    }

    fn submit_for(&mut self, agent: String, action: Action) {
        if self.demo {
            if let Some(chat) = self.account.agents.get_mut(&agent) {
                if matches!(action, Action::Send { .. } | Action::SaveDraft { .. }) {
                    self.edits.remove(&agent);
                }
                demo::apply(chat, action);
            }
            return;
        }
        let cmd = Command {
            id: Uuid::new_v4(),
            agent,
            action,
        };
        if let Action::SaveDraft { text, .. } | Action::Send { text, .. } = &cmd.action {
            self.pending = Some((cmd.clone(), text.clone()));
        }
        let _ = self.worker.send.send(Work::Act(cmd));
    }
}
