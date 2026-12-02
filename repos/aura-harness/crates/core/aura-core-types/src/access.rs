//! [`Access`]: which agents may use something, such as an integration's
//! tools or a vault entry. Shared by `aura-engine-integrations` and
//! `aura-store-vault`, so both check access the same way.

use serde::{Deserialize, Serialize};

/// Which agents may use a thing: every agent, or only the listed agents
/// and the members of the listed channels.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", tag = "kind")]
pub enum Access {
    /// Every agent.
    #[default]
    AllAgents,
    /// Only these agents (hex ids) and the members of these channels;
    /// both empty means none.
    Only {
        /// Agent ids
        #[serde(default)]
        agents: Vec<String>,
        /// Channel ids
        #[serde(default)]
        channels: Vec<String>,
    },
}

impl Access {
    /// Whether `agent`, a member of `channel` if any, may use it.
    #[must_use]
    pub fn allows(&self, agent: &str, channel: Option<&str>) -> bool {
        match self {
            Self::AllAgents => true,
            Self::Only { agents, channels } => {
                agents.iter().any(|allowed| allowed == agent)
                    || channel.is_some_and(|channel| channels.iter().any(|c| c == channel))
            }
        }
    }

    /// A few words for the panel.
    #[must_use]
    pub fn describe(&self) -> String {
        match self {
            Self::AllAgents => "all agents".to_string(),
            Self::Only { agents, channels } if agents.is_empty() && channels.is_empty() => {
                "no agents".to_string()
            }
            Self::Only { agents, channels } => {
                format!("{} agents, {} channels", agents.len(), channels.len())
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn access_lets_listed_agents_and_channels_in() {
        assert!(Access::AllAgents.allows("a", None));
        let only = Access::Only {
            agents: vec!["a".to_string()],
            channels: vec!["c".to_string()],
        };
        assert!(only.allows("a", None));
        assert!(only.allows("b", Some("c")));
        assert!(!only.allows("b", Some("d")));
        assert!(!only.allows("b", None));
        let none = Access::Only {
            agents: Vec::new(),
            channels: Vec::new(),
        };
        assert_eq!(none.describe(), "no agents");
        assert_eq!(only.describe(), "1 agents, 1 channels");
    }

    #[test]
    fn access_keeps_its_json_shape() {
        let json = serde_json::to_string(&Access::AllAgents).unwrap();
        assert_eq!(json, r#"{"kind":"all_agents"}"#);
        let only: Access = serde_json::from_str(r#"{"kind":"only","agents":["a"]}"#).unwrap();
        assert_eq!(
            only,
            Access::Only {
                agents: vec!["a".to_string()],
                channels: Vec::new(),
            }
        );
    }
}
