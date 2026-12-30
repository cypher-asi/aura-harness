//! Persistent auth state for every provider.
//!
//! Layout under the vault root (`~/.aura` by default):
//!
//! - ZID session: keyring `aura/zid`, fallback `zid.json`. The zOS
//!   session that `aura/credentials` and `credentials.json` held before
//!   is deleted at the next ZID sign-in or sign-out, never read.
//! - `auth/index.json`: non-secret [`LinkedAccount`] metadata and issued
//!   client ids. Written atomically with mode 0600. A link that no longer
//!   parses (one owned by a zOS user) is dropped when the index is read.
//! - Subscription tokens: keyring `aura/<provider>:<link id>`, fallback
//!   `auth/secrets/<link id>.json`. One entry per link keeps each secret
//!   well under platform keyring size limits.
//!
//! Every operation re-reads the index so a CLI command and a running
//! TUI observe each other's changes. Secrets are kept once read: a
//! link's tokens until the index shows another expiry for it (every
//! refresh or sign-in, by any process, changes it), the ZID session for
//! [`ZID_SESSION_TTL`]. Reading the keyring
//! for every model request opens a Secret Service session each time,
//! and gnome-keyring-daemon aborts under that churn.
//!
//! Keyring calls go through [`os_keyring::Keyring`]: off the caller's
//! thread and time-limited. A ZID session older than its TTL is still
//! returned at once while one background read refreshes it, so
//! [`Vault::zid_session`] (asked on every `owner()`) waits on the
//! keyring only for the first read of the process.

mod links;
pub(crate) mod os_keyring;
mod sealed;
mod slot;
mod zid;

use crate::error::AuthError;
use aura_core_auth::{LinkedAccount, OAuthTokens, Owner, ProviderKind};
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap};
use std::fmt;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};
use tracing::warn;

pub(crate) use os_keyring::Keyring;
use slot::Read;
pub(crate) use slot::{unlock, SecretSlot};

/// Version 2 holds several links per provider for Claude and ChatGPT.
const INDEX_VERSION: u32 = 2;

/// How long a ZID session read is used before it is read again, so a
/// sign-in or sign-out by another process shows up.
const ZID_SESSION_TTL: Duration = Duration::from_secs(30);

/// Secrets this vault read or wrote.
#[derive(Default)]
struct Kept {
    restore: zid::Restore,
    /// The raw ZID session, `None` when signed out, and when it was read
    zid: Option<(Instant, Option<String>)>,
    /// A background read of the ZID session is running
    zid_refreshing: bool,
    /// Bumped by every sign-in and sign-out, so a read that began before
    /// one does not put back what it replaced
    zid_generation: u64,
    /// Tokens by link id, with the link's expiry in the index then
    tokens: HashMap<String, (DateTime<Utc>, OAuthTokens)>,
}

impl fmt::Debug for Kept {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Kept { .. }")
    }
}

#[derive(Debug, Default, Serialize, Deserialize)]
struct Index {
    version: u32,
    #[serde(default, deserialize_with = "links::readable")]
    links: Vec<LinkedAccount>,
    /// Client ids issued to unfinished sign-ins, keyed `provider|owner`,
    /// so a retry reuses the registration instead of minting another.
    #[serde(default)]
    issued_clients: BTreeMap<String, String>,
}

/// On-disk auth state.
#[derive(Debug, Clone)]
pub struct Vault {
    root: PathBuf,
    /// `None` keeps secrets in files only
    keyring: Option<Keyring>,
    /// Whether `AURA_STATE_KEY_FILE` may name the file seal's key
    seal_key_from_env: bool,
    kept: Arc<Mutex<Kept>>,
}

impl Vault {
    /// Vault at `~/.aura`, keyring-first.
    ///
    /// # Errors
    ///
    /// Returns [`AuthError::NoHomeDir`] when the home directory is unknown.
    pub fn default_location() -> Result<Self, AuthError> {
        let root = dirs::home_dir()
            .map(|h| h.join(".aura"))
            .ok_or(AuthError::NoHomeDir)?;
        Ok(Self {
            root,
            keyring: Some(Keyring::system()),
            seal_key_from_env: true,
            kept: Arc::default(),
        })
    }

    /// File-only vault rooted at `root` (tests, sandboxes).
    #[must_use]
    pub fn files_at(root: impl Into<PathBuf>) -> Self {
        Self {
            root: root.into(),
            keyring: None,
            seal_key_from_env: false,
            kept: Arc::default(),
        }
    }

    /// Vault rooted at `root` over `keyring` (tests).
    #[cfg(test)]
    pub(crate) fn with_keyring(root: impl Into<PathBuf>, keyring: Keyring) -> Self {
        Self {
            root: root.into(),
            keyring: Some(keyring),
            seal_key_from_env: false,
            kept: Arc::default(),
        }
    }

    fn kept(&self) -> MutexGuard<'_, Kept> {
        self.kept.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Vault root directory.
    #[must_use]
    pub fn root(&self) -> &Path {
        &self.root
    }

    fn slot(&self, keyring_user: &str, path: PathBuf) -> SecretSlot {
        let slot = match &self.keyring {
            Some(keyring) => SecretSlot::keyring(keyring.clone(), keyring_user, path),
            None => SecretSlot::file(path),
        };
        // A file-only vault (tests, sandboxes) keeps its key under its
        // root, whatever the environment names.
        slot.sealed(sealed::FileSeal::for_root(
            &self.root,
            self.seal_key_from_env,
        ))
    }

    fn zid_slot(&self) -> SecretSlot {
        self.slot("zid", self.root.join("zid.json"))
    }

    /// Where the zOS session was kept, before ZID: only ever cleared.
    fn zos_slot(&self) -> SecretSlot {
        self.slot("credentials", self.root.join("credentials.json"))
    }

    fn link_slot(&self, link: &LinkedAccount) -> SecretSlot {
        self.slot(
            &format!("{}:{}", link.provider.id(), link.id),
            self.root
                .join("auth")
                .join("secrets")
                .join(format!("{}.json", link.id)),
        )
    }

    fn index_path(&self) -> PathBuf {
        self.root.join("auth").join("index.json")
    }

    // ---- index -----------------------------------------------------------

    fn load_index(&self) -> Index {
        let Some(raw) = slot::load_from_path(&self.index_path()) else {
            return Index {
                version: INDEX_VERSION,
                ..Index::default()
            };
        };
        match serde_json::from_str(&raw) {
            Ok(index) => index,
            Err(e) => {
                warn!(error = %e, "Auth index is unreadable; treating as empty");
                Index {
                    version: INDEX_VERSION,
                    ..Index::default()
                }
            }
        }
    }

    fn save_index(&self, index: &Index) -> Result<(), AuthError> {
        slot::save_to_path(&self.index_path(), &serde_json::to_string_pretty(index)?)
    }

    fn update_index<T>(&self, f: impl FnOnce(&mut Index) -> T) -> Result<T, AuthError> {
        let mut index = self.load_index();
        index.version = INDEX_VERSION;
        let out = f(&mut index);
        self.save_index(&index)?;
        Ok(out)
    }

    /// Tokens for `link`; `None` also when the keyring could not be read.
    #[must_use]
    pub fn tokens(&self, link: &LinkedAccount) -> Option<OAuthTokens> {
        self.read_tokens(link).ok().flatten()
    }

    /// Tokens for `link`, as kept since they were last read while the
    /// index still has the link's expiry from then.
    ///
    /// # Errors
    ///
    /// Fails when the keyring could not say whether it holds them.
    pub fn read_tokens(&self, link: &LinkedAccount) -> Result<Option<OAuthTokens>, AuthError> {
        if let Some((_, tokens)) = self
            .kept()
            .tokens
            .get(&link.id)
            .filter(|(expires_at, _)| *expires_at == link.expires_at)
        {
            return Ok(Some(tokens.clone()));
        }
        let tokens = match self.link_slot(link).read() {
            Read::Found(raw) => serde_json::from_str::<OAuthTokens>(&raw)
                .map_err(|e| warn!(error = %e, link = %link.id, "Stored tokens unreadable"))
                .ok(),
            Read::Absent => None,
            Read::Unanswered(reason) => return Err(AuthError::CredentialKeyring(reason)),
        };
        let mut kept = self.kept();
        match &tokens {
            Some(tokens) => {
                kept.tokens
                    .insert(link.id.clone(), (link.expires_at, tokens.clone()));
            }
            None => {
                kept.tokens.remove(&link.id);
            }
        }
        Ok(tokens)
    }

    /// Drop what is kept of `link`'s tokens, so they are read again.
    pub fn forget_tokens(&self, link: &LinkedAccount) {
        self.kept().tokens.remove(&link.id);
    }

    /// Drop every secret kept (the ZID session and all tokens), so each
    /// is read again: after the keyring was unlocked, what read as
    /// signed out may be there now. A read already running when this is
    /// called does not put back what it found.
    pub fn forget_kept(&self) {
        let mut kept = self.kept();
        kept.zid = None;
        kept.zid_generation += 1;
        kept.tokens.clear();
    }

    /// Replace the tokens for `link`, whose expiry in the index becomes
    /// theirs.
    ///
    /// # Errors
    ///
    /// Propagates storage failures.
    pub fn save_tokens(&self, link: &LinkedAccount, tokens: &OAuthTokens) -> Result<(), AuthError> {
        self.save_link_tokens(link, tokens.expires_at, tokens)
    }

    fn save_link_tokens(
        &self,
        link: &LinkedAccount,
        expires_at: DateTime<Utc>,
        tokens: &OAuthTokens,
    ) -> Result<(), AuthError> {
        self.link_slot(link).save(&serde_json::to_string(tokens)?)?;
        self.kept()
            .tokens
            .insert(link.id.clone(), (expires_at, tokens.clone()));
        Ok(())
    }

    /// Delete the tokens for `link`, keeping its metadata.
    ///
    /// # Errors
    ///
    /// Propagates storage failures.
    pub fn clear_tokens(&self, link: &LinkedAccount) -> Result<(), AuthError> {
        self.forget_tokens(link);
        self.link_slot(link).clear_plan()
    }

    // ---- issued client ids -----------------------------------------------

    fn client_key(provider: ProviderKind, owner: &Owner) -> String {
        format!("{}|{owner}", provider.id())
    }

    /// Client id issued to an unfinished sign-in for `owner`.
    #[must_use]
    pub fn issued_client(&self, provider: ProviderKind, owner: &Owner) -> Option<String> {
        self.load_index()
            .issued_clients
            .get(&Self::client_key(provider, owner))
            .cloned()
    }

    /// Remember (or with `None`, forget) an issued client id.
    ///
    /// # Errors
    ///
    /// Propagates storage failures.
    pub fn set_issued_client(
        &self,
        provider: ProviderKind,
        owner: &Owner,
        client: Option<&str>,
    ) -> Result<(), AuthError> {
        let key = Self::client_key(provider, owner);
        self.update_index(|index| match client {
            Some(c) => {
                index.issued_clients.insert(key, c.to_string());
            }
            None => {
                index.issued_clients.remove(&key);
            }
        })
    }
}

#[cfg(test)]
mod tests;
