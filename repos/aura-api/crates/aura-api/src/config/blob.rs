//! Reading the Vercel Blob settings: the read-write token and its timeout.

use super::env::Env;
use super::{BlobConfig, ConfigError, Secret};

/// What a Vercel Blob read-write token starts with.
const TOKEN_PREFIX: &str = "vercel_blob_rw_";

impl BlobConfig {
    /// Read only private storage settings for server-side operator tools.
    ///
    /// # Errors
    /// Returns a configuration error for malformed settings.
    pub fn from_env() -> Result<Option<Self>, ConfigError> {
        blob(&Env::new(|name: &str| std::env::var(name).ok()))
    }
}

/// The Blob settings, or `None` without `BLOB_READ_WRITE_TOKEN`. The
/// timeout is checked even then, so a bad value is never silently kept.
pub(super) fn blob<F: Fn(&str) -> Option<String>>(
    env: &Env<F>,
) -> Result<Option<BlobConfig>, ConfigError> {
    let timeout = env.secs("AURA_API_BLOB_TIMEOUT_SECS", 30, 1, 300)?;
    let Some(token) = env.text("BLOB_READ_WRITE_TOKEN") else {
        return Ok(None);
    };
    let store_id = store_id(&token)
        .ok_or_else(|| ConfigError::Invalid {
            var: "BLOB_READ_WRITE_TOKEN",
            why: "must be a Vercel Blob read-write token: vercel_blob_rw_<store id>_<secret>"
                .to_string(),
        })?
        .to_string();
    Ok(Some(BlobConfig {
        read_write_token: Secret::new(token),
        store_id,
        timeout,
    }))
}

/// The store id in a token of the form `vercel_blob_rw_<store id>_<secret>`:
/// 1 to 63 ASCII letters and digits (it names the store's host), and a
/// secret of printable ASCII (it goes in a header). `None` for anything
/// else.
pub(super) fn store_id(token: &str) -> Option<&str> {
    let (store, secret) = token.strip_prefix(TOKEN_PREFIX)?.split_once('_')?;
    let store_ok =
        (1..=63).contains(&store.len()) && store.bytes().all(|c| c.is_ascii_alphanumeric());
    let secret_ok = !secret.is_empty() && secret.bytes().all(|c| c.is_ascii_graphic());
    (store_ok && secret_ok).then_some(store)
}
