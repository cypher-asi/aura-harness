//! Provider identifiers and credential ownership.

use serde::{Deserialize, Serialize};
use std::fmt;
use std::str::FromStr;

/// Header the Codex backend requires to select the ChatGPT account.
pub const CHATGPT_ACCOUNT_HEADER: &str = "ChatGPT-Account-ID";

/// Every auth method Aura understands.
///
/// `Local` and `Zid` are identities (who owns this machine's
/// credentials); `Chatgpt` and `Claude` are subscriptions that supply
/// inference credentials and are linked to an identity.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ProviderKind {
    /// No account; local models only.
    Local,
    /// ZID account, signed in through zauth: the bearer for every Aura
    /// service.
    Zid,
    /// Personal ChatGPT plan.
    Chatgpt,
    /// Personal Claude Pro/Max plan.
    Claude,
    /// OpenRouter account (user-owned API key, billed to its credits).
    #[serde(rename = "openrouter")]
    OpenRouter,
    /// Personal SuperGrok or X Premium plan.
    Grok,
}

impl ProviderKind {
    /// Every subscription provider, in display order.
    pub const SUBSCRIPTIONS: [Self; 4] =
        [Self::Chatgpt, Self::Claude, Self::Grok, Self::OpenRouter];

    /// Stable lowercase id used on the CLI and on disk.
    #[must_use]
    pub const fn id(self) -> &'static str {
        match self {
            Self::Local => "local",
            Self::Zid => "zid",
            Self::Chatgpt => "chatgpt",
            Self::Claude => "claude",
            Self::OpenRouter => "openrouter",
            Self::Grok => "grok",
        }
    }

    /// Human-readable name.
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Local => "Local",
            Self::Zid => "ZID",
            Self::Chatgpt => "ChatGPT",
            Self::Claude => "Claude",
            Self::OpenRouter => "OpenRouter",
            Self::Grok => "Grok",
        }
    }

    /// Whether this provider supplies inference credentials linked to an identity.
    #[must_use]
    pub const fn is_subscription(self) -> bool {
        matches!(
            self,
            Self::Chatgpt | Self::Claude | Self::Grok | Self::OpenRouter
        )
    }

    /// Whether one identity may link several accounts of this provider,
    /// which the model layer then routes between: the plans with usage
    /// windows (Claude, ChatGPT). OpenRouter bills one credit balance,
    /// so a new link replaces the old one.
    #[must_use]
    pub const fn allows_several(self) -> bool {
        matches!(self, Self::Chatgpt | Self::Claude | Self::Grok)
    }
}

impl fmt::Display for ProviderKind {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.id())
    }
}

/// Returned when parsing an unrecognised provider id.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("unknown auth provider `{0}` (expected local, zid, chatgpt, claude, grok or openrouter)")]
pub struct UnknownProvider(pub String);

impl FromStr for ProviderKind {
    type Err = UnknownProvider;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        match s.trim().to_ascii_lowercase().as_str() {
            "local" => Ok(Self::Local),
            "zid" | "zero" => Ok(Self::Zid),
            "chatgpt" | "openai" => Ok(Self::Chatgpt),
            "claude" | "anthropic" => Ok(Self::Claude),
            "openrouter" | "open-router" | "or" => Ok(Self::OpenRouter),
            "grok" | "xai" | "x-ai" => Ok(Self::Grok),
            other => Err(UnknownProvider(other.to_string())),
        }
    }
}

/// The identity that owns a subscription link.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Owner {
    /// Not signed in to any account.
    Local,
    /// A ZID user, keyed by its zauth identity id (the access token's
    /// `sub`).
    Zid {
        /// zauth identity id.
        user_id: String,
    },
}

impl fmt::Display for Owner {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Local => f.write_str("local"),
            Self::Zid { user_id } => write!(f, "zid:{user_id}"),
        }
    }
}

impl Owner {
    /// The already authenticated subject of a ZID session or delegated
    /// receipt. Never treat a missing subject as a local identity.
    #[must_use]
    pub fn from_subject(subject: &str) -> Option<Self> {
        (!subject.trim().is_empty()).then(|| Self::Zid {
            user_id: subject.to_owned(),
        })
    }

    /// Whether the user signed in as `self` may manage a machine placed
    /// by `placed`: wake it, kill it, replace it, pull its work or send
    /// it work.
    ///
    /// A machine placed by this computer's local profile stays manageable
    /// after a ZID sign-in. That profile is this computer before sign-in,
    /// and the machine keeps the plan secrets it was given. Two ZID users
    /// cannot manage each other, and signing out does not manage a ZID
    /// user's machines.
    #[must_use]
    pub fn manages(&self, placed: &Self) -> bool {
        self == placed || matches!((self, placed), (Self::Zid { .. }, Self::Local))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_subject_must_name_an_account() {
        assert_eq!(Owner::from_subject(" "), None);
        assert_eq!(
            Owner::from_subject("one"),
            Some(Owner::Zid {
                user_id: "one".into()
            })
        );
    }

    #[test]
    fn provider_ids_round_trip() {
        for kind in [
            ProviderKind::Local,
            ProviderKind::Zid,
            ProviderKind::Chatgpt,
            ProviderKind::Claude,
            ProviderKind::OpenRouter,
            ProviderKind::Grok,
        ] {
            assert_eq!(kind.id().parse::<ProviderKind>().unwrap(), kind);
            assert_eq!(
                serde_json::to_value(kind).unwrap(),
                serde_json::json!(kind.id()),
                "serialized id matches the CLI id"
            );
        }
        assert_eq!(
            "or".parse::<ProviderKind>().unwrap(),
            ProviderKind::OpenRouter
        );
        assert!(ProviderKind::OpenRouter.is_subscription());
        assert_eq!(
            "Anthropic".parse::<ProviderKind>().unwrap(),
            ProviderKind::Claude
        );
        assert!("github".parse::<ProviderKind>().is_err());
    }

    #[test]
    fn owner_serialises_tagged() {
        let owner = Owner::Zid {
            user_id: "u-1".into(),
        };
        let json = serde_json::to_value(&owner).unwrap();
        assert_eq!(json["kind"], "zid");
        assert_eq!(json["user_id"], "u-1");
        assert_eq!(owner.to_string(), "zid:u-1");
    }

    #[test]
    fn a_signed_in_user_manages_this_computers_local_profile() {
        let alice = Owner::Zid {
            user_id: "alice".into(),
        };
        let bob = Owner::Zid {
            user_id: "bob".into(),
        };
        assert!(alice.manages(&alice));
        assert!(Owner::Local.manages(&Owner::Local));
        assert!(alice.manages(&Owner::Local));
        assert!(!Owner::Local.manages(&alice));
        assert!(!alice.manages(&bob));
    }
}
