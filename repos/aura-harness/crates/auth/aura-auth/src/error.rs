//! Error types for the auth composition crate.

use std::path::PathBuf;

pub use aura_auth_zos::ZosError;

/// Errors from credential storage or any auth provider.
#[derive(Debug, thiserror::Error)]
pub enum AuthError {
    /// zOS API client failure.
    #[error(transparent)]
    Zos(#[from] ZosError),

    /// A provider-level failure (sign-in, refresh, validation).
    #[error(transparent)]
    Provider(#[from] aura_core_auth::AuthError),

    /// Failed to read or write the credentials file.
    #[error("credential file I/O error at {path}: {source}")]
    CredentialIo {
        /// File that failed.
        path: PathBuf,
        /// Underlying error.
        source: std::io::Error,
    },

    /// Failed to serialize or deserialize credential data.
    #[error("credential serialization error: {0}")]
    Serialization(#[from] serde_json::Error),

    /// Could not determine the user's home directory for credential storage.
    #[error("unable to determine home directory for credential storage")]
    NoHomeDir,

    /// Unexpected OS keyring failure while saving / loading credentials.
    ///
    /// "No storage" and "no entry" failures are handled transparently
    /// by the vault; this variant carries only the keyring errors we
    /// don't know how to recover from. (Wave 5 / T5.)
    #[error("keyring error: {0}")]
    CredentialKeyring(String),

    /// The OS keyring is locked, so whether it holds the secret is
    /// unknown. Only an explicit unlock ([`crate::unlock_keyring`]) may
    /// open its prompt; never read this as "no secret".
    #[error("{0}")]
    KeyringLocked(String),

    /// A sealed credentials file can't be opened (its key is missing or
    /// another), or one can't be sealed.
    #[error(
        "credentials file {} is sealed but {reason}. Restore that key file \
         (or point AURA_STATE_KEY_FILE at it), or sign in again",
        path.display()
    )]
    CredentialSealed {
        /// The credentials or key file
        path: PathBuf,
        /// What is wrong
        reason: String,
    },
}

impl AuthError {
    /// Whether this is the OS keyring being locked, which an unlock
    /// action may cure.
    #[must_use]
    pub const fn is_keyring_locked(&self) -> bool {
        matches!(self, Self::KeyringLocked(_))
    }
}

impl From<AuthError> for aura_core_auth::AuthError {
    fn from(error: AuthError) -> Self {
        match error {
            AuthError::Provider(e) => e,
            AuthError::Zos(e) => e.into(),
            AuthError::Serialization(e) => Self::Serialization(e),
            other => Self::Storage(other.to_string()),
        }
    }
}
