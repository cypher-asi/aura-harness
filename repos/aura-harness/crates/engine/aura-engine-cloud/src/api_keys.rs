//! boxd API keys (`CreateApiKey`, `ListApiKeys`, `DeleteApiKey`): how a
//! desktop mints a cloud hub its own `org`-kind key at activation
//! (`docs/aura-in-the-cloud.md` P6a, C28), and how it acts with a key it
//! holds to check what that key reaches.
//!
//! ## Invariants
//!
//! - A minted key's raw value lives in a [`BoxdApiKey`], which redacts
//!   itself in `Debug` and zeroes itself on drop. It is never logged.
//! - An `org`-kind key reaches only the org's **shared** machines, and
//!   minting one takes an org admin; a `member` key acts as its maker.

use std::sync::Arc;

use async_trait::async_trait;
use aura_config::BoxdApiKey;

use crate::error::{CloudError, CloudResult};
use crate::provider::VmProvider;

/// What a boxd API key may reach.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ApiKeyKind {
    /// Acts as the user who made it, within one org.
    Member,
    /// A userless service key: the org's shared machines only.
    Org,
}

impl ApiKeyKind {
    /// The name boxd's API uses.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Member => "member",
            Self::Org => "org",
        }
    }

    /// The kind boxd names `raw`; `member`, boxd's default, otherwise.
    #[must_use]
    pub fn parse(raw: &str) -> Self {
        if raw == "org" {
            Self::Org
        } else {
            Self::Member
        }
    }
}

/// A key to mint.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NewApiKey {
    /// Its name, as boxd lists it.
    pub name: String,
    /// Seconds until it expires; `0` never.
    pub expires_in_secs: u64,
    /// The org (by name) it is fenced to; `""` the minting key's own.
    pub org: String,
    /// What it may reach.
    pub kind: ApiKeyKind,
}

/// A key just minted. boxd shows its raw value this once.
#[derive(Debug, Clone)]
pub struct MintedKey {
    /// boxd's id for it, to delete it by.
    pub id: String,
    /// The raw key.
    pub key: BoxdApiKey,
    /// When it expires, in seconds since the epoch; `0` never.
    pub expires_at: i64,
}

/// A key as boxd lists it: never its raw value.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ApiKeyInfo {
    /// boxd's id for it.
    pub id: String,
    /// Its name.
    pub name: String,
    /// What it may reach.
    pub kind: ApiKeyKind,
    /// Whether the caller made it.
    pub mine: bool,
}

/// boxd's API key calls, made with the key a client holds.
#[async_trait]
pub trait ApiKeys: Send + Sync {
    /// Mint `request`'s key.
    ///
    /// # Errors
    /// boxd refused (see [`refuses_minting`]) or couldn't be reached.
    async fn create_api_key(&self, request: &NewApiKey) -> CloudResult<MintedKey>;

    /// The keys the caller made, and the `org`-kind keys of the orgs it
    /// administers.
    ///
    /// # Errors
    /// boxd refused or couldn't be reached.
    async fn list_api_keys(&self) -> CloudResult<Vec<ApiKeyInfo>>;

    /// Delete key `id`.
    ///
    /// # Errors
    /// boxd refused or couldn't be reached.
    async fn delete_api_key(&self, id: &str) -> CloudResult<()>;
}

/// Makes a client that acts with a given boxd key, to check what that
/// key reaches.
pub trait KeyReach: Send + Sync {
    /// A provider acting with `key`.
    ///
    /// # Errors
    /// When no client can be made for it.
    fn with_key(&self, key: &BoxdApiKey) -> CloudResult<Arc<dyn VmProvider>>;
}

/// Whether `err` is boxd refusing to let the calling key mint keys at
/// all: a key that isn't an org admin's, or an API key boxd lets mint
/// nothing. The user then mints one by hand.
#[must_use]
pub fn refuses_minting(err: &CloudError) -> bool {
    match err {
        CloudError::Auth(_) | CloudError::NotOnManaged(_) => true,
        CloudError::Rpc { code, .. } => matches!(
            code.as_str(),
            "PermissionDenied" | "Unauthenticated" | "Unimplemented" | "FailedPrecondition"
        ),
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn kinds_read_as_boxd_names_them() {
        assert_eq!(ApiKeyKind::parse("org"), ApiKeyKind::Org);
        assert_eq!(ApiKeyKind::parse("member"), ApiKeyKind::Member);
        assert_eq!(ApiKeyKind::parse(""), ApiKeyKind::Member);
        assert_eq!(ApiKeyKind::Org.as_str(), "org");
    }

    #[test]
    fn only_refusals_mean_mint_by_hand() {
        let rpc = |code: &str| CloudError::Rpc {
            op: "CreateApiKey",
            code: code.into(),
            message: String::new(),
        };
        assert!(refuses_minting(&rpc("PermissionDenied")));
        assert!(refuses_minting(&CloudError::Auth("no".into())));
        assert!(!refuses_minting(&rpc("Unavailable")));
        assert!(!refuses_minting(&CloudError::Timeout {
            op: "CreateApiKey",
            after: std::time::Duration::from_secs(1),
        }));
    }
}
