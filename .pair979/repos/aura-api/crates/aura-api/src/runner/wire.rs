//! Restricted subset of the q1669 runner protocol. No generic HTTP forwarding.
use serde::Deserialize;

/// Only operations safe to dispatch under an incumbent fence.
pub enum Command {
    Page { finished: usize },
    Enqueue(Enqueue),
    Act(Act),
    Log(Log),
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Enqueue {
    pub push: Push,
    pub origin: Origin,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Push {
    pub branch: String,
    pub head: String,
    pub remote: Option<String>,
}

#[derive(Deserialize, Default)]
#[serde(default, deny_unknown_fields)]
pub struct Origin {
    pub agent: Option<String>,
    pub agent_name: Option<String>,
    pub channel: Option<String>,
    pub found_on_github: bool,
    pub todos: Vec<LinkedTodo>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LinkedTodo {
    pub list: String,
    pub id: String,
    #[serde(default)]
    pub text: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Act {
    pub action: Action,
    pub by: String,
    pub entry: Option<(String, String)>,
}

#[derive(Deserialize)]
#[serde(tag = "action", rename_all = "snake_case", deny_unknown_fields)]
pub enum Action {
    Requeue { id: String },
    Cancel { id: String },
    Prioritize { id: String },
    Unpark { id: String },
    Hold { reason: String },
    Resume {},
    ClearHistory {},
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Log {
    pub id: String,
    pub entry: Option<(String, String)>,
    pub attempt: Option<u32>,
    #[serde(default)]
    pub from: u64,
}
