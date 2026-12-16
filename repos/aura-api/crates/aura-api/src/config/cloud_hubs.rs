//! Server-only Boxd account and private release and slot maps.

use super::env::Env;
use super::{ConfigError, Secret};

/// boxd's home endpoint, when `BOXD_BASE_URL` isn't set.
pub const DEFAULT_BOXD_BASE_URL: &str = "https://boxd.sh:9443";

/// Making users' cloud hubs in the central boxd account.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CloudHubConfig {
    /// JSON array of exact verified ZID subjects with account VM spend authority.
    pub vm_accounts: Option<Secret>,
    /// Independently enrolled managed project seed, absent by default.
    pub recovery_seed: Option<Secret>,
    /// Server-published releases keyed by verified ZID. Never sourced from a device.
    pub releases: Option<Secret>,
    /// Exact preauthorized fleet slots by ZID.
    pub slots: Option<Secret>,
    /// Production account authority; never selected by a desktop.
    pub boxd_api_key: Secret,
    /// The org hubs are made in (`BOXD_ORG`), else the key's own.
    pub org: Option<String>,
    /// boxd's home endpoint (`BOXD_BASE_URL`).
    pub base_url: String,
}

/// The cloud hub settings; `None` without `BOXD_API_KEY`, and the cloud
/// hub routes answer 503.
pub(super) fn cloud_hubs<F: Fn(&str) -> Option<String>>(
    env: &Env<F>,
) -> Result<Option<CloudHubConfig>, ConfigError> {
    let Some(key) = env.text("BOXD_API_KEY") else {
        return Ok(None);
    };
    if !key.starts_with("bxd_") {
        return Err(ConfigError::Invalid {
            var: "BOXD_API_KEY",
            why: "must be a boxd API key (it starts with `bxd_`)".to_string(),
        });
    }
    let base_url = env
        .text("BOXD_BASE_URL")
        .unwrap_or_else(|| DEFAULT_BOXD_BASE_URL.to_string());
    if !base_url.starts_with("https://") && !base_url.starts_with("http://127.0.0.1") {
        return Err(ConfigError::Invalid {
            var: "BOXD_BASE_URL",
            why: "must be an https URL".to_string(),
        });
    }
    Ok(Some(CloudHubConfig {
        vm_accounts: env.text("AURA_API_VM_ACCOUNTS").map(Secret::new),
        recovery_seed: env.text("AURA_API_RECOVERY_SEED").map(Secret::new),
        releases: env.text("AURA_API_CLOUD_RELEASES").map(Secret::new),
        boxd_api_key: Secret::new(key),
        slots: env.text("AURA_API_CLOUD_SLOTS").map(Secret::new),
        org: env.text("BOXD_ORG"),
        base_url,
    }))
}

/// Whether `value` is a sha256: 64 lowercase hex.
#[must_use]
pub fn is_sha256(value: &str) -> bool {
    value.len() == 64
        && value
            .bytes()
            .all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
}

impl CloudHubConfig {
    /// Read just the deployed Boxd settings for offline operator tools.
    ///
    /// # Errors
    /// Returns a configuration error for malformed settings.
    pub fn from_env() -> Result<Option<Self>, ConfigError> {
        cloud_hubs(&Env::new(|key| std::env::var(key).ok()))
    }
}
