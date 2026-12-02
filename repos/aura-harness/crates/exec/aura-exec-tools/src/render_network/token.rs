//! The Render Network access token.

use super::RenderError;
use std::fmt;

/// The variable the token is also read from when none is stored.
pub const RENDER_NETWORK_TOKEN_ENV: &str = "RENDER_NETWORK_TOKEN";

/// Longest token accepted, in bytes. Render documents no format; this
/// only stops a pasted file from being taken for a token.
const MAX_TOKEN_BYTES: usize = 4096;

/// A Render Network access token, created in Render's web app under
/// Access Tokens with the scopes a tool needs. Never printed: `Debug`
/// and `Display` show `AccessToken(***)`, and the only way to the raw
/// value is the crate-private [`AccessToken::expose`], for the one
/// request header a client sends it in.
#[derive(Clone, PartialEq, Eq)]
pub struct AccessToken(String);

impl AccessToken {
    /// A token from `raw`, trimmed.
    ///
    /// # Errors
    /// [`RenderError::InvalidToken`] when it is empty, longer than 4 KiB,
    /// or holds whitespace or control characters (a token is one word;
    /// anything else is a paste of the wrong thing). The error never
    /// carries the value.
    pub fn new(raw: &str) -> Result<Self, RenderError> {
        let raw = raw.trim();
        let problem = if raw.is_empty() {
            Some("is empty")
        } else if raw.len() > MAX_TOKEN_BYTES {
            Some("is longer than 4 KiB, so it isn't a token")
        } else if raw.chars().any(|c| c.is_whitespace() || c.is_control()) {
            Some("holds spaces or control characters; paste only the token")
        } else {
            None
        };
        match problem {
            Some(reason) => Err(RenderError::InvalidToken { reason }),
            None => Ok(Self(raw.to_string())),
        }
    }

    /// Whether this is `candidate`: lets a backend or a test check the
    /// token it was given without reading it.
    #[must_use]
    pub fn matches(&self, candidate: &str) -> bool {
        self.0 == candidate.trim()
    }

    /// The raw token, for the request header only.
    #[allow(dead_code)] // the HTTP client that sends it waits on Render's API reference
    pub(crate) fn expose(&self) -> &str {
        &self.0
    }
}

impl fmt::Debug for AccessToken {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("AccessToken(***)")
    }
}

impl fmt::Display for AccessToken {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("AccessToken(***)")
    }
}
