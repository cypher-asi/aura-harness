use crate::{App, Field, Tap};
use aura_client::Action;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Screen {
    Channels,
    NewChannel,
    Chat,
    Chats,
    Settings,
    Tools,
    EditQueue,
    Review,
    History,
    Models,
    Thinking,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tab {
    Members,
    Queue,
    Tasks,
    Info,
    Usage,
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
        let mut upload = aura_client::Upload::new(name, mime, bytes);
        let chip = match upload.label_after(&files) {
            Ok(chip) => chip,
            Err(e) => {
                self.notice = e.to_string();
                return;
            }
        };
        files.push(upload);
        if let Err(e) = aura_client::attachments(&files) {
            self.notice = e.to_string();
        } else {
            let mut text = self.value(Field::Composer).to_owned();
            if !text.is_empty() && !text.ends_with(char::is_whitespace) {
                text.push(' ');
            }
            text.push_str(&chip);
            self.set_files(files, text);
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
    fn set_files(&mut self, files: Vec<aura_client::Upload>, text: String) {
        self.edit(Field::Composer, text);
        if let Some(d) = self.edits.get_mut(&self.agent) {
            d.uploads = files;
        }
    }
    pub(crate) fn remove_upload(&mut self, i: usize) {
        let mut files = self.files().to_vec();
        if i < files.len() {
            let removed = files.remove(i);
            let text = self.value(Field::Composer);
            let text = removed
                .chip()
                .map_or_else(|| text.to_owned(), |chip| text.replace(&chip, ""));
            self.set_files(files, text);
        }
    }
}
impl App {
    pub(crate) fn phone_action(&mut self, tap: Tap) {
        match tap {
            Tap::Screen(Screen::NewChannel) => {
                self.channel_title.clear();
                self.channel_slug.clear();
                self.show(Screen::NewChannel);
            }
            Tap::Screen(screen) => self.show(screen),
            Tap::Tab(tab) => {
                self.tab = tab;
                self.scroll = 0.;
            }
            Tap::CreateChannel => self.create_channel(),
            Tap::Channel(id) => self.open_channel(id),
            Tap::Configure(choice) => {
                self.submit(Action::Configure(choice));
                self.show(Screen::Chat);
            }
            Tap::ReadPlan(member) => self.read_plan(&member),
            Tap::DecidePlan(build) => self.decide_plan(build),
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

impl App {
    fn create_channel(&mut self) {
        let slug = self.channel_slug.trim().to_lowercase();
        let title = self.channel_title.trim().to_owned();
        if slug.is_empty() || title.is_empty() {
            self.notice = "Enter a title and channel name.".into();
            return;
        }
        if self.account.channels.iter().any(|c| c.slug == slug) {
            self.notice = "This channel name is already in use.".into();
            return;
        }
        if self.demo {
            self.account.channels.push(aura_client::ChannelSummary {
                id: slug.clone(),
                slug: slug.clone(),
                title: title.clone(),
                coordinator_id: format!("demo-{slug}"),
                ..Default::default()
            });
            self.account.agents.insert(
                format!("demo-{slug}"),
                aura_client::Conversation {
                    name: title,
                    ..Default::default()
                },
            );
        } else {
            self.submit_for(
                self.account.coordinator.clone(),
                Action::CreateChannel { slug, title },
            );
        }
        self.search.clear();
        self.show(Screen::Channels);
    }
}

impl App {
    fn read_plan(&mut self, member: &str) {
        if let Some(review) = self
            .account
            .reviews
            .get(&self.channel)
            .into_iter()
            .flatten()
            .find(|r| r.member == member)
        {
            self.plan_edit = Some((review.clone(), review.text.clone()));
            self.show(Screen::Review);
        }
    }
}

impl App {
    fn decide_plan(&mut self, build: bool) {
        if let Some((r, body)) = self.plan_edit.as_ref() {
            let decision = if build {
                aura_client::PlanDecision::Proceed {
                    edited: (&r.text != body).then(|| body.clone()),
                }
            } else {
                aura_client::PlanDecision::Cancel
            };
            self.submit(Action::ReviewPlan {
                channel: self.channel.clone(),
                member: r.member.clone(),
                at_ms: r.at_ms,
                expected_text: r.text.clone(),
                decision,
            });
            self.show(Screen::Chat);
        }
    }
}
