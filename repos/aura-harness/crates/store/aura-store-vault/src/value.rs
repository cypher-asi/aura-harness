//! [`SecretValue`]: a secret in memory. It zeroizes on drop, prints as
//! `…` and has no `Serialize`, so it can't reach JSON, a log or a
//! record by accident.

use crate::error::VaultError;
use crate::name::EntryName;
use serde::{Deserialize, Serialize};
use std::fmt;
use zeroize::Zeroizing;

/// The largest value, in bytes of its text (the node vault's limit).
pub const MAX_VALUE_BYTES: usize = 8 * 1024;

/// What kind of secret an entry holds.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SecretKind {
    /// An API key.
    ApiKey,
    /// A username and its password.
    UsernamePassword,
    /// A token, which may expire.
    Token,
    /// Anything else the user keeps.
    Generic,
}

impl SecretKind {
    /// Its name in the panel and the audit.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::ApiKey => "api key",
            Self::UsernamePassword => "username and password",
            Self::Token => "token",
            Self::Generic => "secret",
        }
    }
}

/// A secret.
#[derive(Clone)]
pub enum SecretValue {
    /// An API key.
    ApiKey(Zeroizing<String>),
    /// A username and password; the username is sealed with the
    /// password, since it is half of the credential.
    UsernamePassword {
        /// The username
        username: Zeroizing<String>,
        /// The password
        password: Zeroizing<String>,
    },
    /// A token, and when it expires if it does.
    Token {
        /// The token
        value: Zeroizing<String>,
        /// When it expires, in ms since the epoch
        expires_at_ms: Option<u64>,
    },
    /// Anything else.
    Generic(Zeroizing<String>),
}

impl SecretValue {
    /// An API key.
    #[must_use]
    pub fn api_key(key: impl Into<String>) -> Self {
        Self::ApiKey(Zeroizing::new(key.into()))
    }

    /// A username and password.
    #[must_use]
    pub fn login(username: impl Into<String>, password: impl Into<String>) -> Self {
        Self::UsernamePassword {
            username: Zeroizing::new(username.into()),
            password: Zeroizing::new(password.into()),
        }
    }

    /// A token expiring at `expires_at_ms`, if it does.
    #[must_use]
    pub fn token(value: impl Into<String>, expires_at_ms: Option<u64>) -> Self {
        Self::Token {
            value: Zeroizing::new(value.into()),
            expires_at_ms,
        }
    }

    /// Any other secret.
    #[must_use]
    pub fn generic(value: impl Into<String>) -> Self {
        Self::Generic(Zeroizing::new(value.into()))
    }

    /// Its kind.
    #[must_use]
    pub const fn kind(&self) -> SecretKind {
        match self {
            Self::ApiKey(_) => SecretKind::ApiKey,
            Self::UsernamePassword { .. } => SecretKind::UsernamePassword,
            Self::Token { .. } => SecretKind::Token,
            Self::Generic(_) => SecretKind::Generic,
        }
    }

    /// The secret itself: the key, password, token or value. Read it
    /// only to send it to its service.
    #[must_use]
    pub fn expose(&self) -> &str {
        match self {
            Self::ApiKey(value) | Self::Generic(value) | Self::Token { value, .. } => value,
            Self::UsernamePassword { password, .. } => password,
        }
    }

    /// The username of a login.
    #[must_use]
    pub fn username(&self) -> Option<&str> {
        match self {
            Self::UsernamePassword { username, .. } => Some(username),
            _ => None,
        }
    }

    /// When a token expires.
    #[must_use]
    pub const fn expires_at_ms(&self) -> Option<u64> {
        match self {
            Self::Token { expires_at_ms, .. } => *expires_at_ms,
            _ => None,
        }
    }

    /// Bytes of text it holds, username included.
    #[must_use]
    pub fn byte_len(&self) -> usize {
        self.expose().len() + self.username().map_or(0, str::len)
    }

    /// Check it may be stored as `name`.
    pub(crate) fn check(&self, name: &EntryName) -> Result<(), VaultError> {
        if self.expose().is_empty() {
            return Err(VaultError::EmptyValue { name: name.clone() });
        }
        let bytes = self.byte_len();
        if bytes > MAX_VALUE_BYTES {
            return Err(VaultError::ValueTooLarge {
                name: name.clone(),
                bytes,
                limit: MAX_VALUE_BYTES,
            });
        }
        Ok(())
    }

    /// The bytes its fingerprint is taken over: the kind, the username
    /// and the secret, each length-prefixed so no two values collide.
    pub(crate) fn fingerprint_input(&self) -> Zeroizing<Vec<u8>> {
        let username = self.username().unwrap_or("");
        let secret = self.expose();
        let mut out = Zeroizing::new(Vec::with_capacity(username.len() + secret.len() + 32));
        out.extend_from_slice(self.kind().name().as_bytes());
        for part in [username, secret] {
            out.extend_from_slice(&(part.len() as u64).to_be_bytes());
            out.extend_from_slice(part.as_bytes());
        }
        out
    }
}

impl fmt::Debug for SecretValue {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "SecretValue({}, …)", self.kind().name())
    }
}

impl fmt::Display for SecretValue {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("…")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn name() -> EntryName {
        EntryName::new("x").unwrap()
    }

    #[test]
    fn a_value_never_prints() {
        let value = SecretValue::login("alice", "hunter2-secret");
        let shown = format!("{value:?} {value}");
        assert!(!shown.contains("alice"), "{shown}");
        assert!(!shown.contains("hunter2"), "{shown}");
    }

    #[test]
    fn sizes_at_the_limit_are_accepted_and_one_past_refused() {
        let at = SecretValue::generic("a".repeat(MAX_VALUE_BYTES));
        assert!(at.check(&name()).is_ok());
        let past = SecretValue::generic("a".repeat(MAX_VALUE_BYTES + 1));
        assert!(matches!(
            past.check(&name()),
            Err(VaultError::ValueTooLarge { bytes, .. }) if bytes == MAX_VALUE_BYTES + 1
        ));
        let login = SecretValue::login("u".repeat(10), "p".repeat(MAX_VALUE_BYTES - 9));
        assert!(login.check(&name()).is_err(), "the username counts");
        assert!(matches!(
            SecretValue::api_key("").check(&name()),
            Err(VaultError::EmptyValue { .. })
        ));
    }

    #[test]
    fn the_fingerprint_input_tells_kinds_and_splits_apart() {
        let a = SecretValue::login("ab", "c").fingerprint_input();
        let b = SecretValue::login("a", "bc").fingerprint_input();
        assert_ne!(*a, *b);
        let key = SecretValue::api_key("k").fingerprint_input();
        let generic = SecretValue::generic("k").fingerprint_input();
        assert_ne!(*key, *generic);
    }

    #[test]
    fn each_kind_reports_its_parts() {
        let token = SecretValue::token("t", Some(5));
        assert_eq!(token.kind(), SecretKind::Token);
        assert_eq!(token.expose(), "t");
        assert_eq!(token.expires_at_ms(), Some(5));
        let login = SecretValue::login("u", "p");
        assert_eq!(login.username(), Some("u"));
        assert_eq!(login.expose(), "p");
        assert_eq!(login.byte_len(), 2);
    }
}
