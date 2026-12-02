//! Preview links: a port an agent publishes so the user can open what it
//! runs there (a web app, an API) from their own machine.
//!
//! A local agent's link is `http://localhost:<port>`; a cloud agent's is
//! a public HTTPS address that only opens with its [`PreviewToken`].
//!
//! ## Invariants
//!
//! - A [`PreviewLabel`] is a slug of 1 to [`MAX_LABEL_LEN`] characters
//!   from `a-z0-9-`, starting and ending with a letter or digit, and
//!   never `default` (boxd's name for a machine's own proxy).
//! - A [`PreviewToken`] never shows in `Debug` or `Display`: only
//!   [`PreviewToken::expose`] hands out its text.

use std::fmt;

use serde::{Deserialize, Serialize};

/// Longest label.
pub const MAX_LABEL_LEN: usize = 20;

/// Lowest port an agent may publish: the ones below are privileged.
pub const MIN_PREVIEW_PORT: u16 = 1024;

/// Why a label or port was refused.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum PreviewError {
    /// The label breaks the slug rule.
    #[error("label `{label}` {reason}")]
    BadLabel {
        /// The label as given.
        label: String,
        /// What is wrong with it.
        reason: &'static str,
    },
    /// The port is privileged or zero.
    #[error("port {0} can't be published: use a port from {MIN_PREVIEW_PORT} to 65535")]
    BadPort(u16),
}

/// The short name of a link, unique on its host (`web`, `api`).
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct PreviewLabel(String);

impl PreviewLabel {
    /// `raw`, trimmed and lower-cased, when it is a valid label.
    ///
    /// # Errors
    ///
    /// [`PreviewError::BadLabel`] saying what breaks the rule.
    pub fn parse(raw: &str) -> Result<Self, PreviewError> {
        let label = raw.trim().to_ascii_lowercase();
        let bad = |reason| PreviewError::BadLabel {
            label: raw.trim().to_string(),
            reason,
        };
        if label.is_empty() {
            return Err(bad("is empty"));
        }
        if label.len() > MAX_LABEL_LEN {
            return Err(bad("is longer than 20 characters"));
        }
        if !label
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
        {
            return Err(bad("may only hold letters, digits and `-`"));
        }
        if label.starts_with('-') || label.ends_with('-') {
            return Err(bad("must start and end with a letter or digit"));
        }
        if label == "default" {
            return Err(bad("is reserved"));
        }
        Ok(Self(label))
    }

    /// The label's text.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for PreviewLabel {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl TryFrom<String> for PreviewLabel {
    type Error = PreviewError;

    fn try_from(raw: String) -> Result<Self, Self::Error> {
        Self::parse(&raw)
    }
}

impl From<PreviewLabel> for String {
    fn from(label: PreviewLabel) -> Self {
        label.0
    }
}

/// `port` when an agent may publish it.
///
/// # Errors
///
/// [`PreviewError::BadPort`] for a privileged port.
pub fn check_port(port: u16) -> Result<u16, PreviewError> {
    if port < MIN_PREVIEW_PORT {
        return Err(PreviewError::BadPort(port));
    }
    Ok(port)
}

/// The secret that opens a public link: 256 random bits as hex.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct PreviewToken(String);

impl PreviewToken {
    /// A fresh token, from two random v4 UUIDs (122 random bits each).
    #[must_use]
    pub fn generate() -> Self {
        let first = uuid::Uuid::new_v4();
        let second = uuid::Uuid::new_v4();
        Self(format!("{}{}", first.simple(), second.simple()))
    }

    /// The token's text, for the one URL that carries it.
    #[must_use]
    pub fn expose(&self) -> &str {
        &self.0
    }

    /// The token's blake3 hash: what a gate keeps and compares.
    #[must_use]
    pub fn hash(&self) -> blake3::Hash {
        blake3::hash(self.0.as_bytes())
    }
}

impl fmt::Debug for PreviewToken {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("PreviewToken(<redacted>)")
    }
}

impl fmt::Display for PreviewToken {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("<redacted>")
    }
}

/// One live link, as the tools return it and the HOST tab lists it.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PreviewLink {
    /// Its label.
    pub label: PreviewLabel,
    /// The port it reaches on the agent's host.
    pub port: u16,
    /// The agent that published it, hex.
    pub agent_id: String,
    /// Where the user opens it. A public link's URL carries its token.
    pub url: String,
    /// What the user or agent should know about it (`this computer only`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub note: Option<String>,
}

impl fmt::Debug for PreviewLink {
    // The URL may carry a token: it is left out.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("PreviewLink")
            .field("label", &self.label)
            .field("port", &self.port)
            .field("agent_id", &self.agent_id)
            .field("note", &self.note)
            .finish_non_exhaustive()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn labels_follow_the_slug_rule() {
        assert_eq!(PreviewLabel::parse(" Web ").unwrap().as_str(), "web");
        assert_eq!(PreviewLabel::parse("api-2").unwrap().as_str(), "api-2");
        for bad in [
            "",
            "-web",
            "web-",
            "web app",
            "web_app",
            "default",
            "a23456789012345678901",
        ] {
            assert!(PreviewLabel::parse(bad).is_err(), "{bad:?}");
        }
    }

    #[test]
    fn labels_validate_when_read() {
        let label: PreviewLabel = serde_json::from_str("\"web\"").unwrap();
        assert_eq!(label.as_str(), "web");
        assert!(serde_json::from_str::<PreviewLabel>("\"no way\"").is_err());
    }

    #[test]
    fn privileged_ports_are_refused() {
        assert_eq!(check_port(5173), Ok(5173));
        assert_eq!(check_port(80), Err(PreviewError::BadPort(80)));
        assert_eq!(check_port(0), Err(PreviewError::BadPort(0)));
    }

    #[test]
    fn tokens_are_long_random_and_never_shown() {
        let token = PreviewToken::generate();
        assert_eq!(token.expose().len(), 64);
        assert_ne!(token, PreviewToken::generate());
        assert!(!format!("{token:?}").contains(token.expose()));
        assert!(!token.to_string().contains(token.expose()));
        let json = serde_json::to_string(&token).unwrap();
        assert!(json.contains(token.expose()), "the wire carries it");
        assert_eq!(token.hash(), blake3::hash(token.expose().as_bytes()));
    }

    #[test]
    fn a_links_debug_leaves_its_url_out() {
        let link = PreviewLink {
            label: PreviewLabel::parse("web").unwrap(),
            port: 5173,
            agent_id: "ab".into(),
            url: "https://x/?aura_preview=secret".into(),
            note: None,
        };
        assert!(!format!("{link:?}").contains("secret"));
    }
}
