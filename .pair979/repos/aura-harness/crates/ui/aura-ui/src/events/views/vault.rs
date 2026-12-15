//! The VAULT screen's views and actions (`docs/render-network-and-vault.md`,
//! phase V4): every vault entry as metadata only, its audit, and what the
//! user asked of it.
//!
//! No view holds a value. A value typed in goes only into a
//! [`VaultAction`], whose `Debug` hides it; a value copied out comes only
//! as a [`RevealedSecret`], which zeroizes on drop, prints `…` and has no
//! `Serialize`.

use aura_core_types::Access;
use serde::{Deserialize, Serialize};
use std::fmt;
use zeroize::Zeroizing;

use super::integrations::IntegrationNote;

/// What kind of secret an entry holds.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum VaultKind {
    /// An API key
    #[default]
    ApiKey,
    /// A token
    Token,
    /// A username and its password
    Login,
    /// Anything else
    Generic,
}

impl VaultKind {
    /// Every kind, in the order Add offers them.
    pub const ALL: [Self; 4] = [Self::ApiKey, Self::Token, Self::Login, Self::Generic];

    /// Its name on the screen.
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::ApiKey => "API key",
            Self::Token => "Token",
            Self::Login => "Username and password",
            Self::Generic => "Secret",
        }
    }
}

/// How an entry stands.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum VaultEntryState {
    /// Usable
    #[default]
    Ok,
    /// It expires within 7 days
    Expiring,
    /// It has expired
    Expired,
    /// Not used in 90 days
    Unused,
    /// Its delivery to cloud machines, or its removal, failed; retried
    DeliveryFailing,
}

/// How an entry may reach a cloud machine.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", tag = "kind")]
pub enum VaultCloud {
    /// It never does
    #[default]
    Never,
    /// A boxd placeholder in `env`, replaced in headers to `hosts` only
    HostBound {
        /// The environment variable holding the placeholder
        env: String,
        /// The hosts the value is sent to
        hosts: Vec<String>,
    },
    /// The machine's tool calls run on the hub
    Proxy,
}

impl VaultCloud {
    /// A few words for the screen.
    #[must_use]
    pub fn describe(&self) -> String {
        match self {
            Self::Never => "never to cloud".to_string(),
            Self::HostBound { env, hosts } => format!("${env} → {}", hosts.join(", ")),
            Self::Proxy => "through the hub".to_string(),
        }
    }
}

/// One entry as the screen shows it: everything but its value.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct VaultEntryView {
    /// Its name (`integration.render-network`)
    pub name: String,
    /// Its label
    #[serde(default)]
    pub label: String,
    /// What it holds
    pub kind: VaultKind,
    /// How it stands
    pub state: VaultEntryState,
    /// The integrations that may use it
    #[serde(default)]
    pub integrations: Vec<String>,
    /// The agents and channels they may use it for
    #[serde(default)]
    pub access: Access,
    /// How it may reach a cloud machine
    #[serde(default)]
    pub cloud: VaultCloud,
    /// When it was last used, to the minute
    #[serde(default)]
    pub last_used_ms: Option<u64>,
    /// 8 hex characters telling values apart, never the value
    pub fingerprint: String,
    /// 1 when created, one more on each rotation
    pub version: u64,
}

/// One audit row as the screen shows it.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct VaultAuditRow {
    /// When it happened
    pub ms: u64,
    /// What happened (`rotate`, `use`, `deny`)
    pub action: String,
    /// The entry, if it was about one
    #[serde(default)]
    pub name: Option<String>,
    /// Who did it (`the user`, `render-network for agent 3f…`)
    pub principal: String,
    /// Fingerprints, or why it was refused
    #[serde(default)]
    pub detail: Option<String>,
    /// How many times: more than 1 for merged uses
    pub count: u32,
}

/// The audit the screen asked for.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct VaultAuditView {
    /// The entry it is about; `None` for every entry
    #[serde(default)]
    pub name: Option<String>,
    /// Its rows, newest first
    pub rows: Vec<VaultAuditRow>,
}

/// The whole VAULT screen.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct VaultView {
    /// Whether values outlive the session: false when the store isn't
    /// sealed, so the vault is kept in memory
    pub persistent: bool,
    /// Every entry, by name
    pub entries: Vec<VaultEntryView>,
    /// The audit, once asked for
    #[serde(default)]
    pub audit: Option<VaultAuditView>,
    /// What the last action said
    #[serde(default)]
    pub note: Option<IntegrationNote>,
}

/// What the user asked of the vault.
#[derive(Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum VaultAction {
    /// Send the screen again
    Refresh,
    /// Make an entry
    Add {
        /// Its name
        name: String,
        /// What it holds
        kind: VaultKind,
        /// The username of a login
        username: Option<String>,
        /// The value; never shown in `Debug`
        secret: String,
    },
    /// Replace an entry's value; an integration's is checked first
    Rotate {
        /// Its name
        name: String,
        /// The username of a login
        username: Option<String>,
        /// The new value; never shown in `Debug`
        secret: String,
    },
    /// Set the integrations that may use an entry
    SetIntegrations {
        /// Its name
        name: String,
        /// Integration ids
        integrations: Vec<String>,
    },
    /// Set the agents and channels it may be used for
    SetAccess {
        /// Its name
        name: String,
        /// Who
        access: Access,
    },
    /// Set how it may reach a cloud machine
    SetCloud {
        /// Its name
        name: String,
        /// How
        cloud: VaultCloud,
    },
    /// Send the audit of one entry, or of all
    Audit {
        /// The entry; `None` for all
        name: Option<String>,
    },
    /// Copy an entry's value to the clipboard, the name typed to confirm
    Reveal {
        /// Its name
        name: String,
        /// What the user typed
        typed: String,
    },
    /// Delete an entry
    Delete {
        /// Its name
        name: String,
    },
    /// Replace the vault key, so older copies of every value are unreadable
    Rekey,
}

impl fmt::Debug for VaultAction {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Refresh => f.write_str("Refresh"),
            Self::Add { name, kind, .. } => {
                write!(f, "Add {{ name: {name:?}, kind: {kind:?}, secret: … }}")
            }
            Self::Rotate { name, .. } => write!(f, "Rotate {{ name: {name:?}, secret: … }}"),
            Self::SetIntegrations { name, integrations } => f
                .debug_struct("SetIntegrations")
                .field("name", name)
                .field("integrations", integrations)
                .finish(),
            Self::SetAccess { name, access } => f
                .debug_struct("SetAccess")
                .field("name", name)
                .field("access", access)
                .finish(),
            Self::SetCloud { name, cloud } => f
                .debug_struct("SetCloud")
                .field("name", name)
                .field("cloud", cloud)
                .finish(),
            Self::Audit { name } => f.debug_struct("Audit").field("name", name).finish(),
            Self::Reveal { name, typed } => f
                .debug_struct("Reveal")
                .field("name", name)
                .field("typed", typed)
                .finish(),
            Self::Delete { name } => f.debug_struct("Delete").field("name", name).finish(),
            Self::Rekey => f.write_str("Rekey"),
        }
    }
}

/// A value on its way to the clipboard. It zeroizes on drop, prints `…`
/// and has no `Serialize`, so it reaches no log, record or JSON.
#[derive(Clone, PartialEq, Eq)]
pub struct RevealedSecret(Zeroizing<String>);

impl RevealedSecret {
    /// Wrap `value`.
    #[must_use]
    pub fn new(value: impl Into<String>) -> Self {
        Self(Zeroizing::new(value.into()))
    }

    /// The value, for the clipboard only.
    #[must_use]
    pub fn expose(&self) -> &str {
        &self.0
    }
}

impl fmt::Debug for RevealedSecret {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("…")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn no_action_shows_a_value_in_debug() {
        let actions = [
            VaultAction::Add {
                name: "n".to_string(),
                kind: VaultKind::Login,
                username: Some("alice".to_string()),
                secret: "hunter2".to_string(),
            },
            VaultAction::Rotate {
                name: "n".to_string(),
                username: Some("alice".to_string()),
                secret: "hunter2".to_string(),
            },
        ];
        for action in actions {
            let shown = format!("{action:?}");
            assert!(!shown.contains("hunter2"), "{shown}");
            assert!(!shown.contains("alice"), "{shown}");
        }
    }

    #[test]
    fn a_revealed_secret_prints_an_ellipsis() {
        let secret = RevealedSecret::new("rndr_abc");
        assert_eq!(format!("{secret:?}"), "…");
        assert_eq!(secret.expose(), "rndr_abc");
    }

    #[test]
    fn cloud_delivery_describes_itself() {
        let bound = VaultCloud::HostBound {
            env: "RENDER_TRANSFER".to_string(),
            hosts: vec!["a.io".to_string(), "b.io".to_string()],
        };
        assert_eq!(bound.describe(), "$RENDER_TRANSFER → a.io, b.io");
        assert_eq!(VaultCloud::Proxy.describe(), "through the hub");
    }
}
