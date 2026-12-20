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
    pub shipped_from: Option<ShippedFrom>,
}

/// Where the agent ran when it shipped, as the hub's queue records it.
#[derive(Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ShippedFrom {
    Local,
    Cloud,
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

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn an_enqueue_may_say_where_its_agent_shipped_from() {
        let push = json!({"branch": "aura/x", "head": "abc"});
        for (origin, cloud) in [
            (json!({"shipped_from": "cloud"}), Some(true)),
            (json!({"shipped_from": "local"}), Some(false)),
            (json!({}), None),
        ] {
            let sent = json!({"push": push, "origin": origin});
            let enqueue: Enqueue = serde_json::from_value(sent).unwrap();
            let said = enqueue.origin.shipped_from;
            assert_eq!(said.map(|from| matches!(from, ShippedFrom::Cloud)), cloud);
        }
        let unknown = json!({"push": push, "origin": {"shipped_from": "moon"}});
        assert!(serde_json::from_value::<Enqueue>(unknown).is_err());
    }
}
