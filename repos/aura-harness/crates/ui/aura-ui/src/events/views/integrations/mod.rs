//! The integrations the Integrations panel lists (see
//! `docs/integrations.md`).

mod changes;
mod field_kind;

pub use changes::{IntegrationChanges, IntegrationCredentials, IntegrationFieldValue};
pub use field_kind::IntegrationFieldKind;
use serde::{Deserialize, Serialize};

/// Whether an integration is ready.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum IntegrationState {
    /// Signed in and ready
    Connected,
    /// Not signed in
    #[default]
    NotConnected,
    /// Signed in but can't work as set, or its last action failed
    Failed,
    /// An action is running (Connect or Test)
    Busy,
    /// Its status is being checked: listed before its check came back
    Checking,
}

/// One setting of an integration.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct IntegrationFieldView {
    /// Key it is stored under
    pub key: String,
    /// Label
    pub label: String,
    /// Value set, or its default
    #[serde(default)]
    pub value: Option<String>,
    /// The values it takes
    #[serde(default)]
    pub kind: IntegrationFieldKind,
}

/// One integration as the panel shows it.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct IntegrationView {
    /// Stable id (`github`)
    pub id: String,
    /// Name
    pub name: String,
    /// One glyph, from the manifest. The panel draws none (the dot and
    /// the name only); kept for front ends that want one.
    pub icon: String,
    /// One line on what it is
    pub description: String,
    /// What it gives aura
    #[serde(default)]
    pub provides: Vec<String>,
    /// Whether it is ready
    pub state: IntegrationState,
    /// How it is signed in, how to sign in, or what is wrong
    pub status: String,
    /// What Connect asks for (`Token`, `API key`); `None` when it takes
    /// no key
    #[serde(default)]
    pub takes_key: Option<String>,
    /// What Connect asks for when it signs in with a username and
    /// password: the two prompts' labels
    #[serde(default)]
    pub takes_login: Option<LoginLabels>,
    /// The command that signs in, for a CLI login (`gh auth login`)
    #[serde(default)]
    pub login: Option<String>,
    /// Whether a key is stored, so Disconnect has something to remove
    #[serde(default)]
    pub stored: bool,
    /// Its settings
    #[serde(default)]
    pub config: Vec<IntegrationFieldView>,
    /// Its agent tools' names
    #[serde(default)]
    pub tools: Vec<String>,
    /// Who may use it
    #[serde(default)]
    pub access: String,
    /// What its last action said
    #[serde(default)]
    pub note: Option<IntegrationNote>,
}

/// The labels of a username-and-password Connect's two prompts.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct LoginLabels {
    /// What the username is called (`OTOY username`)
    pub username: String,
    /// What the password is called (`Password`)
    pub password: String,
}

/// What an integration's last action said.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct IntegrationNote {
    /// What it said (`signed in as octocat`)
    pub text: String,
    /// Whether the action worked
    pub ok: bool,
    /// Which action it was: each one finished in the session counts one
    /// up, so a front end tells a new note from one it has shown, even
    /// when it says the same
    pub seq: u64,
}

/// What the user asked of an integration.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", tag = "kind")]
pub enum IntegrationAction {
    /// Send the list again
    Refresh,
    /// Check the key and store it
    Connect {
        /// The key; never shown in `Debug`
        secret: String,
    },
    /// Check a username and password and store them
    ConnectLogin {
        /// The username; never shown in `Debug`
        username: String,
        /// The password; never shown in `Debug`
        password: String,
    },
    /// Set a setting
    Configure {
        /// Its key
        key: String,
        /// Its value; empty clears it
        value: String,
    },
    /// Run the health check
    Test,
    /// Remove the stored key
    Disconnect,
    /// Apply what its page changed: each setting, then the sign-in
    Save {
        /// What changed; its secrets never shown in `Debug`
        changes: IntegrationChanges,
    },
}

impl std::fmt::Debug for IntegrationAction {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Refresh => f.write_str("Refresh"),
            Self::Connect { .. } => f.write_str("Connect { secret: … }"),
            Self::ConnectLogin { .. } => f.write_str("ConnectLogin { username: …, password: … }"),
            Self::Configure { key, value } => f
                .debug_struct("Configure")
                .field("key", key)
                .field("value", value)
                .finish(),
            Self::Test => f.write_str("Test"),
            Self::Disconnect => f.write_str("Disconnect"),
            Self::Save { changes } => f.debug_struct("Save").field("changes", changes).finish(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_connect_never_shows_its_key() {
        let action = IntegrationAction::Connect {
            secret: "ghp_secret".to_string(),
        };
        assert!(!format!("{action:?}").contains("ghp_secret"));
    }

    #[test]
    fn a_save_never_shows_its_key() {
        let action = IntegrationAction::Save {
            changes: IntegrationChanges {
                config: Vec::new(),
                credentials: Some(IntegrationCredentials::Key {
                    secret: "ghp_secret".to_string(),
                }),
            },
        };
        assert!(!format!("{action:?}").contains("ghp_secret"));
    }

    #[test]
    fn a_login_connect_shows_neither_half() {
        let action = IntegrationAction::ConnectLogin {
            username: "alice".to_string(),
            password: "hunter2".to_string(),
        };
        let shown = format!("{action:?}");
        assert!(
            !shown.contains("alice") && !shown.contains("hunter2"),
            "{shown}"
        );
    }
}
