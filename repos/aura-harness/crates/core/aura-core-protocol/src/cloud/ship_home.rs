//! A cloud node asking its hub to publish a branch its agent shipped.
//!
//! A managed machine's workspace has no `origin`, so `git_ship` there
//! can't push. The node sends the hub a [`SHIP_HOME_CALL`] over the mesh
//! link, as an [`super::IntegrationCall`]; the hub takes the branch from
//! the node, pushes it to the project's remote and answers. A hub from
//! before this call answers it as an unknown tool, which fails the ship.

use serde::{Deserialize, Serialize};

/// The name of the call. Not a tool an agent sees: the node's `git_ship`
/// makes it.
pub const SHIP_HOME_CALL: &str = "aura_ship_home";

/// How long the hub is given to answer, in seconds: fetching the branch
/// from the node and pushing it.
pub const SHIP_HOME_SECS: u64 = 5 * 60;

/// The arguments of a [`SHIP_HOME_CALL`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ShipHome {
    /// The branch the agent shipped
    pub branch: String,
    /// The commit it points at
    pub head: String,
}

/// The hub's answer to a [`SHIP_HOME_CALL`] it carried out.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ShippedHome {
    /// The remote the branch is on now (`origin`); `None` when the
    /// project has no remote and keeps the commit for a local landing.
    #[serde(default)]
    pub remote: Option<String>,
}

/// The name of the call a node makes for the newest commits of the
/// project's merge queue target, which its workspace can't fetch: the
/// hub fetches them from `origin` and uploads those the machine lacks
/// to the node. Not a tool an agent sees: `git_ship` and
/// `git_start_task` make it. A hub from before this call answers it as
/// an unknown tool, and the node goes on from the commits it has.
pub const TARGET_HOME_CALL: &str = "aura_target_home";

/// How long the hub is given to answer a [`TARGET_HOME_CALL`], in
/// seconds: a fetch from `origin` and an upload to the node.
pub const TARGET_HOME_SECS: u64 = 2 * 60;

/// The arguments of a [`TARGET_HOME_CALL`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TargetHome {
    /// The merge queue's target branch (`main`)
    pub target: String,
    /// The newest commit of it the machine has: what its hub sent last,
    /// else the commit it was seeded at
    pub have: String,
}

/// The hub's answer to a [`TARGET_HOME_CALL`] it carried out.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TargetSent {
    /// The target's commit on `origin`
    pub tip: String,
    /// How many commits the hub uploaded to the node; `0` when the
    /// machine had them all and nothing was sent
    #[serde(default)]
    pub commits: u64,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_target_call_and_its_answer_round_trip() {
        let call = TargetHome {
            target: "main".to_string(),
            have: "a".repeat(40),
        };
        let json = serde_json::to_value(&call).unwrap();
        assert_eq!(serde_json::from_value::<TargetHome>(json).unwrap(), call);
        let sent = TargetSent {
            tip: "b".repeat(40),
            commits: 3,
        };
        let json = serde_json::to_value(&sent).unwrap();
        assert_eq!(serde_json::from_value::<TargetSent>(json).unwrap(), sent);
        let bare = format!(r#"{{"tip":"{}"}}"#, "b".repeat(40));
        assert_eq!(
            serde_json::from_str::<TargetSent>(&bare).unwrap().commits,
            0
        );
    }

    #[test]
    fn the_call_and_its_answer_round_trip() {
        let call = ShipHome {
            branch: "aura/fix-rus1".into(),
            head: "0123456789abcdef0123456789abcdef01234567".into(),
        };
        let json = serde_json::to_value(&call).unwrap();
        assert_eq!(serde_json::from_value::<ShipHome>(json).unwrap(), call);
        for remote in [Some("origin".to_string()), None] {
            let answer = ShippedHome { remote };
            let json = serde_json::to_value(&answer).unwrap();
            assert_eq!(serde_json::from_value::<ShippedHome>(json).unwrap(), answer);
        }
        let bare: ShippedHome = serde_json::from_str("{}").unwrap();
        assert_eq!(bare.remote, None);
    }
}
