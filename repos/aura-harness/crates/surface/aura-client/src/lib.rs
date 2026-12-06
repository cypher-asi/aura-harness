//! Account state shared by native clients and the harness account service.
//!
//! Layer: surface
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
    pub agents: BTreeMap<String, Conversation>,
}

#[derive(Clone, Debug, Default, Deserialize, Serialize, PartialEq, Eq)]
pub struct Conversation {
    pub name: String,
    pub messages: Vec<Message>,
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
    pub version: u64,
    pub text: String,
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
pub struct Message {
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
    Place { target: Location, proof: String },
    Send { text: String, draft_version: u64 },
    SaveDraft { text: String, version: u64 },
    Respond { request: String, allow: bool },
    Cancel,
    Open,
}

pub mod transport;

#[derive(Clone, Copy, Debug, Default, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Location {
    #[default]
    Cloud,
    Local,
}
