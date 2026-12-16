//! [`VaultError`]: what can go wrong. Every variant names the entry it
//! is about, if any, and none carries a value or anything read from a
//! value row.

use crate::name::EntryName;
use crate::policy::{DenyReason, Principal};

/// A vault failure.
#[derive(Debug, thiserror::Error)]
pub enum VaultError {
    /// The name breaks the rules.
    #[error("`{name}` isn't a valid entry name: use 1 to 128 of a-z, 0-9, '.', '_' and '-'")]
    InvalidName {
        /// The refused name, cut
        name: String,
    },
    /// The value is empty.
    #[error("`{name}`'s value is empty")]
    EmptyValue {
        /// The entry
        name: EntryName,
    },
    /// The value is too large.
    #[error("`{name}`'s value is {bytes} bytes; the limit is {limit}")]
    ValueTooLarge {
        /// The entry
        name: EntryName,
        /// Its size
        bytes: usize,
        /// The limit
        limit: usize,
    },
    /// The metadata breaks a rule.
    #[error("`{name}`: {reason}")]
    InvalidMeta {
        /// The entry
        name: EntryName,
        /// Which rule
        reason: &'static str,
    },
    /// An entry of that name exists.
    #[error("the vault already holds `{name}`")]
    Exists {
        /// The entry
        name: EntryName,
    },
    /// No entry of that name exists.
    #[error("the vault holds no `{name}`")]
    NotFound {
        /// The entry
        name: EntryName,
    },
    /// The vault holds as many entries as it may.
    #[error("the vault is full: it holds at most {limit} entries")]
    Full {
        /// The limit
        limit: usize,
    },
    /// The caller may not do this; audited as `deny`.
    #[error("{principal} may not use `{name}`: {reason}")]
    Denied {
        /// The entry
        name: EntryName,
        /// Who asked
        principal: Principal,
        /// Why not
        reason: DenyReason,
    },
    /// The caller may not do something to the whole vault; audited as
    /// `deny`.
    #[error("{principal} may not {action}: only the user or the hub may")]
    NotAllowed {
        /// Who asked
        principal: Principal,
        /// What they tried
        action: &'static str,
    },
    /// The stored value doesn't belong to the entry: a row swapped in
    /// from another entry or an older version. It is never used.
    #[error("`{name}`'s stored value doesn't match the entry ({what}); it was not used")]
    Tampered {
        /// The entry
        name: EntryName,
        /// What didn't match
        what: &'static str,
    },
    /// The value doesn't open with the vault key.
    #[error("`{name}`'s value doesn't open with the vault key")]
    Unreadable {
        /// The entry
        name: EntryName,
    },
    /// Entries exist but the vault key is gone.
    #[error("the vault key is missing, so `{name}` can't be opened")]
    MissingKey {
        /// The entry
        name: EntryName,
    },
    /// The vault was opened read-only.
    #[error("the vault is open read-only here; change it in the running app")]
    ReadOnly,
    /// A stored row doesn't decode.
    #[error("a vault row ({row}) doesn't decode: {detail}")]
    Corrupt {
        /// Which row
        row: String,
        /// Where it broke, never its content
        detail: String,
    },
    /// The store failed.
    #[error("the vault's store failed while {context}: {detail}")]
    Store {
        /// What it was doing
        context: String,
        /// The store's error
        detail: String,
    },
}

impl VaultError {
    /// A store failure while `context`.
    pub(crate) fn store(context: impl Into<String>, detail: impl std::fmt::Display) -> Self {
        Self::Store {
            context: context.into(),
            detail: detail.to_string(),
        }
    }

    /// A row of `row` that doesn't decode. Only where `serde_json`
    /// broke is kept: its messages can quote the input.
    pub(crate) fn corrupt(row: impl Into<String>, error: &serde_json::Error) -> Self {
        Self::Corrupt {
            row: row.into(),
            detail: format!(
                "{:?} error at line {} column {}",
                error.classify(),
                error.line(),
                error.column()
            ),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_decoding_error_never_quotes_the_row() {
        let error = serde_json::from_str::<u64>(r#""hunter2-secret""#).unwrap_err();
        assert!(error.to_string().contains("hunter2"), "serde quotes it");
        let ours = VaultError::corrupt("val/x", &error).to_string();
        assert!(!ours.contains("hunter2"), "{ours}");
    }
}
