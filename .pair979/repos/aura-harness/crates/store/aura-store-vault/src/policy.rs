//! Who may use what: an entry's [`Policy`], the [`Principal`] acting,
//! the [`UseContext`] of an integration's call and the [`RevealGrant`]
//! the UI builds.

use crate::name::EntryName;
pub use aura_core_types::Access;
use serde::{Deserialize, Serialize};
use std::fmt;

/// Which integrations may use an entry, and on behalf of which agents.
/// Both parts are checked on every use.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Policy {
    /// Integration ids that may use it; empty means none.
    #[serde(default)]
    pub integrations: Vec<String>,
    /// The agents and channels they may use it for.
    #[serde(default)]
    pub access: Access,
}

impl Policy {
    /// The default for `name`: only the integration owning it, for every
    /// agent. An entry no integration owns may be used by none until the
    /// user names one.
    #[must_use]
    pub fn default_for(name: &EntryName) -> Self {
        Self {
            integrations: name
                .owner_integration()
                .map(|owner| vec![owner.to_string()])
                .unwrap_or_default(),
            access: Access::AllAgents,
        }
    }

    /// Why `context` may not use the entry, or `None` when it may.
    #[must_use]
    pub fn refuses(&self, context: &UseContext) -> Option<DenyReason> {
        if !self.integrations.contains(&context.integration) {
            return Some(DenyReason::Integration);
        }
        if let Some(agent) = &context.agent {
            if !self.access.allows(agent, context.channel.as_deref()) {
                return Some(DenyReason::Agent);
            }
        }
        None
    }
}

/// Who is acting on the vault.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", tag = "kind")]
pub enum Principal {
    /// The user, through the app's UI.
    User,
    /// The hub itself: its cloud sync, or a migration.
    Hub,
    /// An integration, on behalf of an agent.
    Integration {
        /// The integration's id
        id: String,
        /// The agent it acts for (hex id); `None` when it acts for the
        /// user (Test, Connect, its status)
        #[serde(default)]
        agent: Option<String>,
        /// The agent's channel, if any
        #[serde(default)]
        channel: Option<String>,
        /// Whether the agent called from its cloud machine, through the
        /// hub (phase C2). Absent from rows written before it.
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        cloud: bool,
    },
}

impl Principal {
    /// Whether it may create, change or delete entries.
    #[must_use]
    pub const fn may_write(&self) -> bool {
        matches!(self, Self::User | Self::Hub)
    }
}

impl fmt::Display for Principal {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::User => f.write_str("the user"),
            Self::Hub => f.write_str("the hub"),
            Self::Integration {
                id,
                agent: Some(agent),
                cloud: true,
                ..
            } => write!(f, "{id} for agent {agent} from its cloud machine"),
            Self::Integration {
                id,
                agent: Some(agent),
                ..
            } => write!(f, "{id} for agent {agent}"),
            Self::Integration {
                id, agent: None, ..
            } => write!(f, "{id} for the user"),
        }
    }
}

/// An integration's call that wants an entry.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UseContext {
    /// The integration's id
    pub integration: String,
    /// The agent it acts for (hex id); `None` when it acts for the user,
    /// when only the policy's integrations are checked
    pub agent: Option<String>,
    /// The agent's channel, if any
    pub channel: Option<String>,
    /// Whether the agent calls from its cloud machine, through the hub
    pub cloud: bool,
}

impl UseContext {
    /// `integration` acting for `agent`, a member of `channel` if any.
    #[must_use]
    pub fn for_agent(integration: &str, agent: &str, channel: Option<&str>) -> Self {
        Self {
            integration: integration.to_string(),
            agent: Some(agent.to_string()),
            channel: channel.map(str::to_string),
            cloud: false,
        }
    }

    /// The same call, made by the agent from its cloud machine (C2).
    #[must_use]
    pub const fn from_cloud(mut self) -> Self {
        self.cloud = true;
        self
    }

    /// `integration` acting for the user: Test, Connect, its status.
    #[must_use]
    pub fn for_user(integration: &str) -> Self {
        Self {
            integration: integration.to_string(),
            agent: None,
            channel: None,
            cloud: false,
        }
    }

    /// The principal it audits as.
    #[must_use]
    pub fn principal(&self) -> Principal {
        Principal::Integration {
            id: self.integration.clone(),
            agent: self.agent.clone(),
            channel: self.channel.clone(),
            cloud: self.cloud,
        }
    }
}

/// The user's confirmation to reveal an entry: the name they typed. The
/// vault reveals only when it matches the entry's name exactly. Only the
/// app's UI builds one; no HTTP route or CLI command does.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RevealGrant {
    typed: String,
}

impl RevealGrant {
    /// The grant for what the user typed to confirm.
    #[must_use]
    pub fn typed(typed: impl Into<String>) -> Self {
        Self {
            typed: typed.into(),
        }
    }

    /// Whether it confirms `name`.
    #[must_use]
    pub fn confirms(&self, name: &EntryName) -> bool {
        self.typed == name.as_str()
    }
}

/// Why a use, a reveal or a change was refused.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DenyReason {
    /// The policy doesn't name the integration.
    Integration,
    /// The policy doesn't allow the agent or its channel.
    Agent,
    /// The principal may not change the vault.
    ReadOnly,
    /// The name typed to reveal doesn't match.
    NotConfirmed,
    /// The entry isn't delivered to cloud machines.
    NotDeliverable,
    /// The integration doesn't run its tools for cloud agents.
    NotForCloud,
}

impl fmt::Display for DenyReason {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Integration => "its policy doesn't name that integration",
            Self::Agent => "its policy doesn't allow that agent or channel",
            Self::ReadOnly => "only the user or the hub may change the vault",
            Self::NotConfirmed => "the name typed to confirm doesn't match",
            Self::NotDeliverable => "it isn't delivered to cloud machines",
            Self::NotForCloud => "that integration doesn't run for cloud agents",
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn context(integration: &str, agent: &str, channel: Option<&str>) -> UseContext {
        UseContext::for_agent(integration, agent, channel)
    }

    #[test]
    fn the_default_policy_names_only_the_owner() {
        let name = EntryName::integration("render-network").unwrap();
        let policy = Policy::default_for(&name);
        assert_eq!(policy.refuses(&context("render-network", "a", None)), None);
        assert_eq!(
            policy.refuses(&context("runpod", "a", None)),
            Some(DenyReason::Integration)
        );
        let generic = Policy::default_for(&EntryName::new("my-key").unwrap());
        assert_eq!(
            generic.refuses(&context("runpod", "a", None)),
            Some(DenyReason::Integration)
        );
    }

    #[test]
    fn a_policy_checks_the_agent_and_its_channel() {
        let policy = Policy {
            integrations: vec!["runpod".to_string()],
            access: Access::Only {
                agents: vec!["a".to_string()],
                channels: vec!["c".to_string()],
            },
        };
        assert_eq!(policy.refuses(&context("runpod", "a", None)), None);
        assert_eq!(policy.refuses(&context("runpod", "b", Some("c"))), None);
        assert_eq!(
            policy.refuses(&context("runpod", "b", Some("d"))),
            Some(DenyReason::Agent)
        );
        assert_eq!(policy.refuses(&UseContext::for_user("runpod")), None);
        assert_eq!(
            policy.refuses(&UseContext::for_user("boxd")),
            Some(DenyReason::Integration)
        );
    }

    #[test]
    fn only_the_user_and_the_hub_write() {
        assert!(Principal::User.may_write());
        assert!(Principal::Hub.may_write());
        assert!(!context("runpod", "a", None).principal().may_write());
    }

    #[test]
    fn a_grant_confirms_only_the_exact_name() {
        let name = EntryName::new("integration.runpod").unwrap();
        assert!(RevealGrant::typed("integration.runpod").confirms(&name));
        assert!(!RevealGrant::typed("integration.runpod ").confirms(&name));
        assert!(!RevealGrant::typed("Integration.runpod").confirms(&name));
    }
}
