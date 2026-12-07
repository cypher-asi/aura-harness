//! Account state shared by native clients and the harness account service.
//!
//! Layer: surface
pub use aura_ui::events::{ChannelPostAuthor, ChannelPostView, ChannelSummary};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use uuid::Uuid;

#[derive(Clone, Debug, Default, Deserialize, Serialize, PartialEq, Eq)]
pub struct Account {
    #[serde(default)]
    pub location: Option<Location>,
    #[serde(default)]
    pub requested_location: Location,
    pub coordinator: String,
    #[serde(default)]
    pub projects: Vec<aura_ui::events::ProjectSummary>,
    #[serde(default)]
    pub channels: Vec<aura_ui::events::ChannelSummary>,
    #[serde(default)]
    pub posts: BTreeMap<String, Vec<ChannelPostView>>,
    #[serde(default)]
    pub queues: BTreeMap<String, Vec<String>>,
    pub agents: BTreeMap<String, Conversation>,
}

#[derive(Clone, Debug, Default, Deserialize, Serialize, PartialEq, Eq)]
pub struct Conversation {
    pub name: String,
    pub messages: Vec<Message>,
    #[serde(default)]
    pub queue: Vec<aura_ui::events::QueuedItemView>,
    #[serde(default)]
    pub tasks: Vec<aura_ui::events::TaskView>,
    #[serde(default)]
    pub plans: Vec<aura_ui::events::PlanView>,
    pub streaming: String,
    pub busy: bool,
    pub approvals: BTreeMap<String, Approval>,
    pub draft: Draft,
}

#[derive(Clone, Debug, Default, Deserialize, Serialize, PartialEq, Eq)]
pub struct Draft {
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub uploads: Vec<Upload>,
    pub version: u64,
    pub text: String,
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
pub struct Message {
    #[serde(default)]
    pub at_ms: Option<u64>,
    pub author: String,
    pub text: String,
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
pub struct Approval {
    pub tool: String,
    pub description: String,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct Snapshot {
    pub revision: Uuid,
    pub account: Account,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Command {
    pub id: Uuid,
    pub agent: String,
    pub action: Action,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Action {
    Queue {
        id: u64,
        change: QueueChange,
    },
    Place {
        target: Location,
        proof: String,
    },
    Send {
        text: String,
        draft_version: u64,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        uploads: Vec<Upload>,
    },
    SaveDraft {
        text: String,
        version: u64,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        uploads: Vec<Upload>,
    },
    Respond {
        request: String,
        allow: bool,
    },
    Cancel,
    Open,
    OpenChannel {
        channel: String,
    },
}

pub mod transport;
mod uploads;
pub use uploads::{attachments, Upload};

#[derive(Clone, Copy, Debug, Default, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Location {
    #[default]
    Cloud,
    Local,
}

pub mod composer;

mod queue;
pub use queue::QueueChange;
