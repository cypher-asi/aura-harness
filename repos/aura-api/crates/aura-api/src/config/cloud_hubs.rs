//! Cloud hubs (`crate::cloud_hubs`): the central boxd account's key and
//! the build every hub runs.

use super::env::Env;
use super::{ConfigError, Secret};

/// boxd's home endpoint, when `BOXD_BASE_URL` isn't set.
pub const DEFAULT_BOXD_BASE_URL: &str = "https://boxd.sh:9443";

/// The hub build, when `AURA_HUB_BUILD_URL` isn't set: the cloud build
/// CI publishes to the repository's `hub-build` release
/// (`.github/ci-workflows/hub-build.yml`), with its sha256 at the same
/// URL plus `.sha256`.
pub const DEFAULT_HUB_BUILD_URL: &str =
    "https://github.com/cypher-asi/aura-harness/releases/download/hub-build/aura";

/// Making users' cloud hubs in the central boxd account.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CloudHubConfig {
    /// The central account's key (`BOXD_API_KEY`): a `member` key of an
    /// org admin, so it makes private machines and may mint `org`-kind
    /// keys. It never leaves aura-api.
    pub boxd_api_key: Secret,
    /// The org hubs are made in (`BOXD_ORG`), else the key's own.
    pub org: Option<String>,
    /// boxd's home endpoint (`BOXD_BASE_URL`).
    pub base_url: String,
    /// The build every hub runs.
    pub build: HubBuild,
}

/// Where the hub's build comes from: chosen here, never by a caller.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HubBuild {
    /// An https URL of the linux `aura` binary built without
    /// `local-shell` (`AURA_HUB_BUILD_URL`).
    pub url: String,
    /// Its sha256 (`AURA_HUB_BUILD_SHA256`); when unset, read from
    /// `<url>.sha256` at each new hub.
    pub sha256: Option<String>,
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
        boxd_api_key: Secret::new(key),
        org: env.text("BOXD_ORG"),
        base_url,
        build: hub_build(env)?,
    }))
}

fn hub_build<F: Fn(&str) -> Option<String>>(env: &Env<F>) -> Result<HubBuild, ConfigError> {
    let url = env
        .text("AURA_HUB_BUILD_URL")
        .unwrap_or_else(|| DEFAULT_HUB_BUILD_URL.to_string());
    if !url.starts_with("https://") || url.contains(['\'', '"', ' ', '\\', '$', '`']) {
        return Err(ConfigError::Invalid {
            var: "AURA_HUB_BUILD_URL",
            why: "must be a plain https URL".to_string(),
        });
    }
    let sha256 = env.text("AURA_HUB_BUILD_SHA256");
    if let Some(sha) = &sha256 {
        if !is_sha256(sha) {
            return Err(ConfigError::Invalid {
                var: "AURA_HUB_BUILD_SHA256",
                why: "must be 64 lowercase hex".to_string(),
            });
        }
    }
    Ok(HubBuild { url, sha256 })
}

/// Whether `value` is a sha256: 64 lowercase hex.
#[must_use]
pub fn is_sha256(value: &str) -> bool {
    value.len() == 64
        && value
            .bytes()
            .all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
}
