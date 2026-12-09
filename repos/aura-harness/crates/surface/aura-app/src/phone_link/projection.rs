//! [`Projection`]: the state a phone sees, kept from the commands the
//! session sends its UI.
//!
//! It never asks the session for anything: it reads the same stream the
//! window draws from. So a channel's timeline holds what the desktop has
//! loaded or seen live: each channel whose chat it opened, and every
//! turn since it started.

use super::chat::Chat;
use aura_ui::events::{ChannelCommand, ChannelPostAuthor, ChannelPostView, ChannelSummary};
use aura_ui::{UiCommand, UiEvent};
use aura_ui_relay::{
    clip_end, clip_start, Author, Channel, Command, DeviceState, Message, MAX_MESSAGES, PROTOCOL,
};
use std::collections::{HashMap, HashSet, VecDeque};

/// What a phone's command comes to in this app ([`Projection::command`]).
#[derive(Debug)]
pub struct Applied {
    /// The event for the session
    pub event: UiEvent,
    /// For an answered approval, the command that closes its card in the
    /// UI
    pub close: Option<UiCommand>,
}

/// A channel as the desktop lists it.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Listed {
    id: String,
    slug: String,
    title: String,
    /// Its coordinator (hex id)
    coordinator: String,
}

/// What the phone sees, and a version that counts its changes. The
/// phone link keeps one for the phones on aura-api; the desktop window
/// keeps one for its own phone view, when it is narrow.
#[derive(Debug, Default)]
pub struct Projection {
    channels: Vec<Listed>,
    /// Whether a channel list has come yet: until then any agent's chat
    /// may turn out to be a coordinator's
    listed: bool,
    /// Chats by agent (hex id): only coordinators' once channels are
    /// listed
    chats: HashMap<String, Chat>,
    /// Each channel's newest posts, by channel id
    posts: HashMap<String, VecDeque<Message>>,
    /// Agents in a turn, as the agent list says
    running: HashSet<String>,
    /// The agent the UI's unaddressed chat commands are for
    active: Option<String>,
    version: u64,
}

impl Projection {
    /// Counts every change the phone would see.
    #[must_use]
    pub const fn version(&self) -> u64 {
        self.version
    }

    /// Take in a command the session sent the UI.
    pub fn apply(&mut self, command: &UiCommand) {
        if self.changed_by(command) {
            self.version += 1;
        }
    }

    /// Take in an event the UI sent the session: an approval answered on
    /// the desktop leaves the phone too.
    pub fn observe(&mut self, event: &UiEvent) {
        if let UiEvent::Approve(id) | UiEvent::ApproveAlways(id) | UiEvent::Deny(id) = event {
            self.close_approval(id);
        }
    }

    /// Drop the approval `id` from every chat; the agent whose it was.
    pub(super) fn close_approval(&mut self, id: &str) -> Option<String> {
        let owner = self
            .chats
            .iter_mut()
            .find_map(|(agent, chat)| chat.close(id).then(|| agent.clone()));
        if owner.is_some() {
            self.version += 1;
        }
        owner
    }

    /// What a phone's `command` comes to in this app: the event to send
    /// the session, as the UI would have, and for an answered approval
    /// the command that closes its card in the UI. `None` (logged) for a
    /// channel this app doesn't list.
    pub fn command(&mut self, command: Command) -> Option<Applied> {
        let event = match command {
            Command::Send { channel, text } => UiEvent::UserMessage {
                agent_id: self.listed_coordinator(&channel)?,
                text,
                shown: false,
                attachments: Vec::new(),
            },
            Command::Approve { request } => return Some(self.answered(request, UiEvent::Approve)),
            Command::Deny { request } => return Some(self.answered(request, UiEvent::Deny)),
            Command::Stop { channel } => UiEvent::Cancel(self.listed_coordinator(&channel)?),
        };
        Some(Applied { event, close: None })
    }

    /// The coordinator of `channel`, or `None` (logged) when it isn't
    /// listed.
    fn listed_coordinator(&self, channel: &str) -> Option<String> {
        let agent = self.coordinator_of(channel).map(str::to_string);
        if agent.is_none() {
            tracing::warn!(%channel, "A phone named a channel this app doesn't list");
        }
        agent
    }

    /// The answer `answer` to approval `request`, its card closed here
    /// and, through [`Applied::close`], in the UI, which only closes the
    /// cards it answered itself.
    fn answered(&mut self, request: String, answer: fn(String) -> UiEvent) -> Applied {
        let close = self
            .close_approval(&request)
            .map(|agent_id| UiCommand::ForAgent {
                agent_id,
                command: Box::new(UiCommand::CloseApproval(request.clone())),
            });
        Applied {
            event: answer(request),
            close,
        }
    }

    /// The coordinator (hex id) of channel `channel_id`.
    pub(super) fn coordinator_of(&self, channel_id: &str) -> Option<&str> {
        self.channels
            .iter()
            .find(|channel| channel.id == channel_id)
            .map(|channel| channel.coordinator.as_str())
    }

    fn changed_by(&mut self, command: &UiCommand) -> bool {
        match command {
            UiCommand::SetChannels(channels) => self.set_channels(channels),
            UiCommand::SetAgents(agents) => {
                let running: HashSet<String> = agents
                    .iter()
                    .filter(|agent| agent.running)
                    .map(|agent| agent.id.clone())
                    .collect();
                let changed = running != self.running;
                self.running = running;
                changed
            }
            UiCommand::SetActiveAgent(agent) => {
                self.active = Some(agent.clone());
                false
            }
            UiCommand::Channel(command) => self.channel(command),
            UiCommand::ForAgent { agent_id, command } => match command.as_ref() {
                UiCommand::Channel(inner) => self.channel(inner),
                inner => self
                    .chat_mut(agent_id)
                    .is_some_and(|chat| chat.apply(inner)),
            },
            other => match self.active.clone() {
                Some(active) => self.chat_mut(&active).is_some_and(|chat| chat.apply(other)),
                None => false,
            },
        }
    }

    fn set_channels(&mut self, channels: &[ChannelSummary]) -> bool {
        self.listed = true;
        self.channels = channels
            .iter()
            .filter(|channel| !channel.archived)
            .map(|channel| Listed {
                id: channel.id.clone(),
                slug: channel.slug.clone(),
                title: channel.title.clone(),
                coordinator: channel.coordinator_id.clone(),
            })
            .collect();
        let coordinators: HashSet<&str> = self
            .channels
            .iter()
            .map(|channel| channel.coordinator.as_str())
            .collect();
        self.chats
            .retain(|agent, _| coordinators.contains(agent.as_str()));
        let ids: HashSet<&str> = self.channels.iter().map(|c| c.id.as_str()).collect();
        self.posts.retain(|id, _| ids.contains(id.as_str()));
        true
    }

    fn channel(&mut self, command: &ChannelCommand) -> bool {
        match command {
            ChannelCommand::Post { channel_id, post } => {
                let posts = self.posts.entry(channel_id.clone()).or_default();
                if posts.len() == MAX_MESSAGES {
                    posts.pop_front();
                }
                posts.push_back(post_entry(post));
                true
            }
            ChannelCommand::SetPosts { channel_id, posts } => {
                let skip = posts.len().saturating_sub(MAX_MESSAGES);
                let newest = posts.iter().skip(skip).map(post_entry).collect();
                self.posts.insert(channel_id.clone(), newest);
                true
            }
            _ => false,
        }
    }

    /// `agent`'s chat, made on first use; `None` for an agent that
    /// coordinates no listed channel.
    fn chat_mut(&mut self, agent: &str) -> Option<&mut Chat> {
        let wanted = !self.listed || self.channels.iter().any(|c| c.coordinator == agent);
        wanted.then(|| self.chats.entry(agent.to_string()).or_default())
    }

    /// The state to publish as `name`, at `now_ms`.
    #[must_use]
    pub fn state(&self, name: &str, now_ms: u64) -> DeviceState {
        DeviceState {
            protocol: PROTOCOL,
            name: name.to_string(),
            published_ms: now_ms,
            channels: self
                .channels
                .iter()
                .map(|c| self.channel_state(c))
                .collect(),
        }
    }

    fn channel_state(&self, listed: &Listed) -> Channel {
        let empty = Chat::default();
        let chat = self.chats.get(&listed.coordinator).unwrap_or(&empty);
        let posts = self.posts.get(&listed.id);
        let mut messages = merge(&chat.messages, posts.into_iter().flatten());
        let skip = messages.len().saturating_sub(MAX_MESSAGES);
        messages.drain(..skip);
        Channel {
            id: listed.id.clone(),
            slug: listed.slug.clone(),
            title: listed.title.clone(),
            busy: chat.busy || self.running.contains(&listed.coordinator),
            messages,
            streaming: clip_end(&chat.streaming),
            approvals: chat.approvals.clone(),
        }
    }
}

/// A channel post as a timeline entry.
fn post_entry(post: &ChannelPostView) -> Message {
    let author = match &post.author {
        ChannelPostAuthor::User => Author::User,
        ChannelPostAuthor::Agent { code, name, .. } => Author::Agent {
            name: if name.is_empty() {
                code.clone().unwrap_or_default()
            } else {
                name.clone()
            },
        },
    };
    Message {
        author,
        text: clip_start(&post.text),
        at_ms: Some(post.at_ms),
    }
}

/// A chat's entries and a channel's posts as one list by time, as the
/// desktop shows them (`aura_ui::events::merge_timeline`): an entry with
/// no time counts as now, and on a tie the chat's comes first.
fn merge<'a>(chat: &VecDeque<Message>, posts: impl Iterator<Item = &'a Message>) -> Vec<Message> {
    let mut out = Vec::with_capacity(chat.len() + MAX_MESSAGES);
    let mut messages = chat.iter().peekable();
    let mut posts = posts.peekable();
    loop {
        let next = match (messages.peek(), posts.peek()) {
            (Some(message), Some(post)) => {
                let post_at = post.at_ms.unwrap_or(u64::MAX);
                if message.at_ms.is_some_and(|at| at <= post_at) {
                    messages.next()
                } else {
                    posts.next()
                }
            }
            (Some(_), None) => messages.next(),
            (None, Some(_)) => posts.next(),
            (None, None) => break,
        };
        out.extend(next.cloned());
    }
    out
}
