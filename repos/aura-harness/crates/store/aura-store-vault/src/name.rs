//! [`EntryName`]: an entry's checked name.

use crate::error::VaultError;
use serde::{Deserialize, Serialize};
use std::fmt;

/// The prefix of an integration's entries: `integration.<id>`.
const INTEGRATION_PREFIX: &str = "integration.";

/// An entry's name: 1 to [`Self::MAX_LEN`] of `a-z`, `0-9`, `.`, `_`
/// and `-`. Names aren't secret; they show in the panel and the audit.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct EntryName(String);

impl EntryName {
    /// The longest name.
    pub const MAX_LEN: usize = 128;

    /// `name`, checked.
    ///
    /// # Errors
    /// [`VaultError::InvalidName`] when it is empty, too long or holds
    /// another character.
    pub fn new(name: impl Into<String>) -> Result<Self, VaultError> {
        let name = name.into();
        if is_valid(&name) {
            Ok(Self(name))
        } else {
            Err(VaultError::InvalidName {
                name: shorten(&name),
            })
        }
    }

    /// The entry of integration `id`: `integration.<id>`.
    ///
    /// # Errors
    /// [`VaultError::InvalidName`] when `id` makes an invalid name.
    pub fn integration(id: &str) -> Result<Self, VaultError> {
        Self::new(format!("{INTEGRATION_PREFIX}{id}"))
    }

    /// The name.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }

    /// The integration owning an `integration.<id>[.<more>]` entry.
    #[must_use]
    pub fn owner_integration(&self) -> Option<&str> {
        let rest = self.0.strip_prefix(INTEGRATION_PREFIX)?;
        let owner = rest.split('.').next().unwrap_or(rest);
        (!owner.is_empty()).then_some(owner)
    }
}

fn is_valid(name: &str) -> bool {
    (1..=EntryName::MAX_LEN).contains(&name.len())
        && name.bytes().all(|b| {
            b.is_ascii_lowercase() || b.is_ascii_digit() || matches!(b, b'.' | b'_' | b'-')
        })
}

/// A refused name for an error message, cut so a pasted value can't
/// fill a log.
fn shorten(name: &str) -> String {
    const SHOWN: usize = 40;
    match name.char_indices().nth(SHOWN) {
        Some((cut, _)) => format!("{}…", &name[..cut]),
        None => name.to_string(),
    }
}

impl fmt::Display for EntryName {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl TryFrom<String> for EntryName {
    type Error = VaultError;

    fn try_from(name: String) -> Result<Self, Self::Error> {
        Self::new(name)
    }
}

impl From<EntryName> for String {
    fn from(name: EntryName) -> Self {
        name.0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_at_the_limits_are_accepted_and_one_past_refused() {
        assert!(EntryName::new("a").is_ok());
        assert!(EntryName::new("a".repeat(128)).is_ok());
        assert!(EntryName::new("a".repeat(129)).is_err());
        assert!(EntryName::new("").is_err());
        for bad in ["A", "a b", "a/b", "é", "a:b"] {
            assert!(EntryName::new(bad).is_err(), "{bad}");
        }
        assert!(EntryName::new("integration.render-network_2.x").is_ok());
    }

    #[test]
    fn an_integration_entry_names_its_owner() {
        let main = EntryName::integration("render-network").unwrap();
        assert_eq!(main.as_str(), "integration.render-network");
        assert_eq!(main.owner_integration(), Some("render-network"));
        let transfer = EntryName::new("integration.render-network.transfer").unwrap();
        assert_eq!(transfer.owner_integration(), Some("render-network"));
        assert_eq!(EntryName::new("github").unwrap().owner_integration(), None);
        assert_eq!(
            EntryName::new("integration.").unwrap().owner_integration(),
            None
        );
    }

    #[test]
    fn a_refused_name_is_cut_in_its_error() {
        let error = EntryName::new("X".repeat(500)).unwrap_err().to_string();
        assert!(error.len() < 200, "{error}");
    }

    #[test]
    fn a_name_round_trips_through_json_and_is_checked_on_the_way_in() {
        let name = EntryName::new("integration.runpod").unwrap();
        let json = serde_json::to_string(&name).unwrap();
        assert_eq!(json, r#""integration.runpod""#);
        assert_eq!(serde_json::from_str::<EntryName>(&json).unwrap(), name);
        assert!(serde_json::from_str::<EntryName>(r#""Bad Name""#).is_err());
    }
}
