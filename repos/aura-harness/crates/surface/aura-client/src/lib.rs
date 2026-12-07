//! Account state shared by native clients and the harness account service.
//!
//! Layer: surface
pub use aura_ui::events::{
    ChannelPostAuthor, ChannelPostView, ChannelSummary, PlanDecision, PlanReviewView,
};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use uuid::Uuid;

#[derive(Clone, Debug, Default, Deserialize, Serialize, PartialEq)]
pub struct Account {
    #[serde(default)]
    pub location: Option<Location>,
    #[serde(default)]
    pub requested_location: Location,
    #[serde(default)]
    pub database_status: Option<String>,
    pub coordinator: String,
    #[serde(default)]
    pub projects: Vec<aura_ui::events::ProjectSummary>,
    #[serde(default)]
    pub channels: Vec<aura_ui::events::ChannelSummary>,
    #[serde(default)]
    pub posts: BTreeMap<String, Vec<ChannelPostView>>,
    #[serde(default)]
    pub reviews: BTreeMap<String, Vec<PlanReviewView>>,
    #[serde(default)]
    pub queues: BTreeMap<String, Vec<String>>,
    pub agents: BTreeMap<String, Conversation>,
}

#[derive(Clone, Debug, Default, Deserialize, Serialize, PartialEq)]
pub struct Conversation {
    pub name: String,
    #[serde(default)]
    pub todos: Vec<aura_ui::events::TodoView>,
    pub messages: Vec<Message>,
    #[serde(default)]
    pub context: aura_ui::events::ContextView,
    #[serde(default)]
    pub selected_model: String,
    #[serde(default)]
    pub thinking_level: Option<String>,
    #[serde(default)]
    pub model_options: Vec<aura_ui::events::ModelOptionView>,
    #[serde(default)]
    pub totals: aura_ui::events::SessionTotals,
    #[serde(default)]
    pub thinking: String,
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

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq)]
pub struct Message {
    /// Original harness row, including attachment references, provenance, tool activity and usage.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub detail: Option<Box<aura_ui::events::MessageData>>,
    #[serde(default)]
    pub at_ms: Option<u64>,
    pub author: String,
    pub text: String,
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
pub struct Approval {
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub always: String,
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
    AllowAlways {
        request: String,
    },
    Respond {
        request: String,
        allow: bool,
    },
    CreateChannel {
        slug: String,
        title: String,
    },
    Configure(composer::Preference),
    ReviewPlan {
        channel: String,
        member: String,
        at_ms: u64,
        expected_text: String,
        decision: PlanDecision,
    },
    Cancel,
    Open,
    OpenChannel {
        channel: String,
    },
}

pub mod transport;
mod uploads;
pub use uploads::{attachments, edit_chips, Upload};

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
