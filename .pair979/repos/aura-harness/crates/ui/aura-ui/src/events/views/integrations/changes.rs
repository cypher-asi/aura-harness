//! What one Save on an integration's page changes: the settings edited
//! and the key, or the username and password, typed. Secrets go only
//! here; `Debug` never shows them.

use serde::{Deserialize, Serialize};

/// One setting's new value.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct IntegrationFieldValue {
    /// The key it is stored under
    pub key: String,
    /// Its new value; empty clears it
    pub value: String,
}

/// What signs an integration in, as typed on its page.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", tag = "kind")]
pub enum IntegrationCredentials {
    /// A key or token
    Key {
        /// The key; never shown in `Debug`
        secret: String,
    },
    /// A username and password
    Login {
        /// The username; never shown in `Debug`
        username: String,
        /// The password; never shown in `Debug`
        password: String,
    },
}

impl std::fmt::Debug for IntegrationCredentials {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Key { .. } => f.write_str("Key { secret: … }"),
            Self::Login { .. } => f.write_str("Login { username: …, password: … }"),
        }
    }
}

/// Everything one Save changes, in the order it is applied: each setting,
/// then the sign-in.
#[derive(Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct IntegrationChanges {
    /// The settings changed, in the page's order
    #[serde(default)]
    pub config: Vec<IntegrationFieldValue>,
    /// A key or login typed, to check and store
    #[serde(default)]
    pub credentials: Option<IntegrationCredentials>,
}

impl IntegrationChanges {
    /// Whether it changes nothing.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.config.is_empty() && self.credentials.is_none()
    }
}

impl std::fmt::Debug for IntegrationChanges {
    /// The settings' keys and values, which are not secret, and only
    /// whether credentials were typed.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("IntegrationChanges")
            .field("config", &self.config)
            .field("credentials", &self.credentials)
            .finish()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn changes_show_their_settings_but_never_a_secret() {
        let changes = IntegrationChanges {
            config: vec![IntegrationFieldValue {
                key: "api_url".into(),
                value: "https://x".into(),
            }],
            credentials: Some(IntegrationCredentials::Login {
                username: "alice".into(),
                password: "hunter2".into(),
            }),
        };
        let shown = format!("{changes:?}");
        assert!(shown.contains("api_url"), "{shown}");
        assert!(
            !shown.contains("alice") && !shown.contains("hunter2"),
            "{shown}"
        );
        let key = IntegrationCredentials::Key {
            secret: "ghp_x".into(),
        };
        assert!(!format!("{key:?}").contains("ghp_x"));
    }

    #[test]
    fn changes_round_trip() {
        let changes = IntegrationChanges {
            config: Vec::new(),
            credentials: Some(IntegrationCredentials::Key { secret: "k".into() }),
        };
        let json = serde_json::to_string(&changes).unwrap();
        let back: IntegrationChanges = serde_json::from_str(&json).unwrap();
        assert_eq!(back, changes);
        assert!(!back.is_empty());
        assert!(IntegrationChanges::default().is_empty());
    }
}
