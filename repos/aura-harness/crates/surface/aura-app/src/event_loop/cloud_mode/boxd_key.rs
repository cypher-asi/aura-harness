//! A cloud hub's own boxd key (`docs/aura-in-the-cloud.md` P6a, C28):
//! the `org`-kind key a desktop's `aura cloud activate` wrote to
//! [`HUB_BOXD_KEY_FILE`], and nothing else. Hubs aura-api makes have none
//! for now (C34), so they place nothing and say why.
//!
//! ## Invariants
//!
//! - A cloud hub's boxd credential comes only from that file. A key in
//!   its environment, a `.env` or the Integrations panel is ignored: on
//!   `HUB1` any of them could be a `member` key, which reaches the hub's
//!   own machine.
//! - Without the file (or with an empty one) the hub places nothing and
//!   says why.

use std::path::Path;

use aura_config::{BoxdApiKey, BoxdCredential, CloudConfig};
pub(crate) use aura_engine_cloud::hub_host::HUB_BOXD_KEY_FILE;

/// Why a cloud hub without its own key places nothing. aura-api makes
/// hubs without one for now (`docs/aura-in-the-cloud.md` C34): boxd lets
/// no API key mint keys, so nothing on a desktop's side gives it one
/// either.
pub(crate) const NO_HUB_KEY: &str = "This cloud hub has no boxd key of its own \
     (boxd.key in its data folder), so it places no machines: aura-api makes cloud hubs \
     without one for now, because boxd lets no API key mint keys. Until it has one, place \
     machines from a desktop's hub.";

/// `config` with the key in `key_file` as its only credential.
///
/// # Errors
///
/// [`NO_HUB_KEY`] when the file is missing or empty; the read error
/// otherwise.
pub(crate) async fn with_hub_key(
    mut config: CloudConfig,
    key_file: &Path,
) -> Result<CloudConfig, String> {
    let key = read_hub_key(key_file)
        .await?
        .ok_or_else(|| NO_HUB_KEY.to_string())?;
    config.credential = Some(BoxdCredential::ApiKey(key));
    Ok(config)
}

/// The key in `key_file`; `None` when the file is missing or empty.
///
/// # Errors
///
/// The read error, naming the file.
pub(crate) async fn read_hub_key(key_file: &Path) -> Result<Option<BoxdApiKey>, String> {
    let raw = match tokio::fs::read_to_string(key_file).await {
        Ok(raw) => zeroize::Zeroizing::new(raw),
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(err) => return Err(format!("reading {}: {err}", key_file.display())),
    };
    let key = raw.trim();
    Ok((!key.is_empty()).then(|| BoxdApiKey::new(key)))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn with_env_key() -> CloudConfig {
        CloudConfig {
            credential: Some(BoxdCredential::ApiKey(BoxdApiKey::new("bxd_device_member"))),
            ..CloudConfig::defaults()
        }
    }

    #[tokio::test]
    async fn the_hub_key_file_is_the_only_credential() {
        let dir = tempfile::tempdir().expect("tempdir");
        let file = dir.path().join("boxd.key");
        std::fs::write(&file, "bxd_org_hub_key\n").expect("write");
        let config = with_hub_key(with_env_key(), &file).await.expect("read");
        let Some(BoxdCredential::ApiKey(key)) = config.credential else {
            panic!("an API key");
        };
        assert_eq!(key.expose(), "bxd_org_hub_key");
    }

    #[tokio::test]
    async fn no_key_file_means_no_cloud_not_the_environments_key() {
        let dir = tempfile::tempdir().expect("tempdir");
        let file = dir.path().join("boxd.key");
        let err = with_hub_key(with_env_key(), &file).await.expect_err("none");
        assert_eq!(err, NO_HUB_KEY);
        std::fs::write(&file, "  \n").expect("write");
        let err = with_hub_key(with_env_key(), &file)
            .await
            .expect_err("empty");
        assert_eq!(err, NO_HUB_KEY);
        assert!(HUB_BOXD_KEY_FILE.ends_with("/boxd.key"));
    }

    #[test]
    fn the_missing_key_says_why_and_points_nowhere_that_cant_help() {
        assert!(NO_HUB_KEY.contains("places no machines"), "{NO_HUB_KEY}");
        assert!(NO_HUB_KEY.contains("aura-api makes cloud hubs without one"));
        assert!(
            !NO_HUB_KEY.contains("aura cloud activate"),
            "activation can't mint a hub key either"
        );
    }
}
