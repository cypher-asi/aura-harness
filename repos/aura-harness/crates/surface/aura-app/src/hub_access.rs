//! A cloud hub's access to aura-api (`docs/cloud-isolation.md`, I3): no
//! zID session and no service key, but an Ed25519 key pair the hub made
//! itself and a grant a device of its user made for that key.
//!
//! Activation, which a device drives over boxd `Exec`:
//!
//! 1. `aura hub key` makes the key in `AURA_HOME/hub/hub.key` (`0600`)
//!    and prints its public half ([`ensure_key`], [`public_key`]).
//! 2. The device registers the hub (`POST /v1/hub`) and grants that key
//!    with the user's own zID sign-in (`aura cloud grant-hub`).
//! 3. `aura hub granted` writes what the hub needs to call as itself:
//!    aura-api's origin, its `hub_id` and its user
//!    (`AURA_HOME/hub/hub_grant.json`, [`write_grant`]).
//!
//! `aura hub serve --cloud` then loads both ([`load`]), lets in only the
//! grant's user at its door, beats every [`HEARTBEAT_EVERY`] with its hub
//! token ([`spawn_heartbeat`]), and refuses to start with a zID session
//! on disk ([`refusal`]).
//!
//! # Invariants
//!
//! - The private key never leaves `hub.key`; only [`public_key`] is
//!   printed. Neither file holds a bearer secret for aura-api.
//! - A grant that is revoked or expired stops only the hub's calls to
//!   aura-api (its heartbeat, its record copy); agents keep running.

use anyhow::Context as _;
use aura_hub_client::{HubApi, HubApiError, HubIdentity, HubKey};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::sync::{Arc, OnceLock};
use std::time::Duration;

/// The hub's private key, in its folder.
pub const KEY_FILE: &str = "hub.key";
/// What the hub calls aura-api as, in its folder.
pub const GRANT_FILE: &str = "hub_grant.json";
/// How often a cloud hub says it is up.
pub const HEARTBEAT_EVERY: Duration = Duration::from_secs(60);

/// What the hub calls aura-api as: written at activation, after a device
/// granted the hub's key.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct GrantFile {
    /// aura-api's origin, `https://host[:port]`.
    pub api: String,
    /// The hub's id, as the `hubs` row has it.
    pub hub_id: String,
    /// Its user, a zID identity id: the only account its door lets in.
    pub user: String,
}

/// The hub's folder: `AURA_HOME/hub`.
///
/// # Errors
/// When `AURA_HOME` can't be resolved.
pub fn folder() -> anyhow::Result<PathBuf> {
    Ok(aura_config::AuraHome::resolve()
        .context("resolving AURA_HOME")?
        .path
        .join("hub"))
}

/// The hub's key in `dir`, made (`0600`, in a `0700` folder) the first
/// time.
///
/// # Errors
/// When the folder or the key can't be made or read.
pub fn ensure_key(dir: &Path) -> anyhow::Result<HubKey> {
    make_private_dir(dir)?;
    let path = dir.join(KEY_FILE);
    if path.exists() {
        return HubKey::load(&path).map_err(anyhow::Error::from);
    }
    let mut seed = [0u8; 32];
    rand_core::RngCore::fill_bytes(&mut rand_core::OsRng, &mut seed);
    HubKey::create(&path, &seed).map_err(anyhow::Error::from)
}

/// The public half of `key`, as a device reads it to make the grant.
#[must_use]
pub fn public_key(key: &HubKey) -> serde_json::Value {
    serde_json::json!({ "jwk": key.jwk(), "jkt": key.thumbprint() })
}

/// Keep `grant` in `dir`, readable by the hub alone.
///
/// # Errors
/// When it can't be written.
pub fn write_grant(dir: &Path, grant: &GrantFile) -> anyhow::Result<()> {
    make_private_dir(dir)?;
    let body = serde_json::to_vec_pretty(grant).context("encoding the grant")?;
    let path = dir.join(GRANT_FILE);
    let staged = dir.join(format!("{GRANT_FILE}.new"));
    std::fs::write(&staged, body).with_context(|| format!("writing {}", staged.display()))?;
    restrict(&staged, 0o600)?;
    std::fs::rename(&staged, &path).with_context(|| format!("replacing {}", path.display()))
}

/// The grant kept in `dir`.
///
/// # Errors
/// When it is missing or unreadable.
pub fn read_grant(dir: &Path) -> anyhow::Result<GrantFile> {
    let path = dir.join(GRANT_FILE);
    let body = std::fs::read(&path).with_context(|| {
        format!(
            "reading {}: a cloud hub needs its grant (run `aura hub granted` at activation)",
            path.display()
        )
    })?;
    serde_json::from_slice(&body).with_context(|| format!("reading {}", path.display()))
}

/// The hub's client for aura-api, from the key and grant in `dir`.
///
/// # Errors
/// When either is missing or unreadable.
pub fn load(dir: &Path) -> anyhow::Result<(GrantFile, Arc<HubApi>)> {
    let grant = read_grant(dir)?;
    let key = HubKey::load(&dir.join(KEY_FILE))?;
    let identity = HubIdentity {
        origin: grant.api.clone(),
        hub_id: grant.hub_id.clone(),
        user: grant.user.clone(),
    };
    let api = HubApi::new(identity, key, aura_hub_client::TIMEOUT)?;
    Ok((grant, Arc::new(api)))
}

/// The serving hub's client for aura-api, once a cloud hub started with
/// its grant. Process-wide because a process serves one hub, and the
/// cloud turn path reads it for gateway tokens ([`model_token_for`])
/// without a session field threaded through for it.
static CLIENT: OnceLock<Arc<HubApi>> = OnceLock::new();

/// Make `api` the serving hub's client for aura-api; a second call keeps
/// the first.
pub fn install(api: Arc<HubApi>) {
    let _ = CLIENT.set(api);
}

/// The serving hub's client for aura-api, when this process is a cloud
/// hub with a grant.
#[must_use]
pub fn client() -> Option<Arc<HubApi>> {
    CLIENT.get().cloned()
}

/// A model-gateway token for `agent`'s turn on its machine, when this
/// process is a cloud hub (`docs/cloud-isolation.md` I7): `Some(Ok)` the
/// token, `Some(Err)` when aura-api couldn't give one, `None` when this
/// is no cloud hub and the caller decides.
pub async fn model_token_for(agent: &str) -> Option<Result<String, HubApiError>> {
    let api = client()?;
    Some(api.gateway_token(agent).await)
}

/// Why a cloud hub won't start with what is on its disk, or `None`.
#[must_use]
pub fn refusal(has_zid_session: bool) -> Option<&'static str> {
    has_zid_session.then_some(
        "A cloud hub holds no zID session: it calls aura-api with its own grant. \
         Sign out on the hub (aura logout) and start it again",
    )
}

/// Why a cloud hub won't start with a `DATABASE_URL` set, or `None`: it
/// copies its record through aura-api (`docs/cloud-isolation.md` I4).
#[must_use]
pub fn database_url_refusal(database_url_set: bool) -> Option<&'static str> {
    crate::db_shadow::hub::refusal(database_url_set)
}

/// Beat for the hub every [`HEARTBEAT_EVERY`] until the task is aborted
/// or the process ends: the first beat says it is active. Failures are
/// logged and the next beat tries again; a grant that is no longer live
/// is said once until it is again.
pub fn spawn_heartbeat(api: Arc<HubApi>) -> tokio::task::JoinHandle<()> {
    let wire_version = aura_ui_wire::WIRE_VERSION;
    tokio::spawn(async move {
        let mut active = false;
        let mut warned = false;
        loop {
            match api.heartbeat(wire_version, !active).await {
                Ok(()) => {
                    active = true;
                    warned = false;
                }
                Err(error) => warned = report(&error, warned),
            }
            tokio::time::sleep(HEARTBEAT_EVERY).await;
        }
    })
}

/// Log a failed beat; `true` once a not-live grant has been said.
fn report(error: &HubApiError, warned: bool) -> bool {
    if error.is_not_live() {
        if !warned {
            tracing::error!(
                %error,
                "The hub's grant is revoked or expired: open Aura on a device to grant it again"
            );
        }
        return true;
    }
    tracing::warn!(%error, "The hub's heartbeat failed; trying again in a minute");
    warned
}

fn make_private_dir(dir: &Path) -> anyhow::Result<()> {
    std::fs::create_dir_all(dir).with_context(|| format!("making {}", dir.display()))?;
    restrict(dir, 0o700)
}

#[cfg(unix)]
fn restrict(path: &Path, mode: u32) -> anyhow::Result<()> {
    use std::os::unix::fs::PermissionsExt;
    std::fs::set_permissions(path, std::fs::Permissions::from_mode(mode))
        .with_context(|| format!("restricting {}", path.display()))
}

#[cfg(not(unix))]
fn restrict(_path: &Path, _mode: u32) -> anyhow::Result<()> {
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_key_is_made_once_and_its_public_half_names_it() {
        let dir = tempfile::tempdir().unwrap();
        let hub = dir.path().join("hub");
        let made = ensure_key(&hub).unwrap();
        let again = ensure_key(&hub).unwrap();
        assert_eq!(made.thumbprint(), again.thumbprint(), "made once");
        let public = public_key(&made);
        assert_eq!(public["jkt"], made.thumbprint());
        assert_eq!(public["jwk"]["crv"], "Ed25519");
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = |p: &Path| std::fs::metadata(p).unwrap().permissions().mode() & 0o777;
            assert_eq!(mode(&hub), 0o700);
            assert_eq!(mode(&hub.join(KEY_FILE)), 0o600);
        }
    }

    #[test]
    fn a_grant_round_trips_and_loads_with_the_key() {
        let dir = tempfile::tempdir().unwrap();
        assert!(load(dir.path()).is_err(), "no grant yet");
        ensure_key(dir.path()).unwrap();
        let grant = GrantFile {
            api: "https://api.aura.ai".into(),
            hub_id: "h1".into(),
            user: "u1".into(),
        };
        write_grant(dir.path(), &grant).unwrap();
        assert_eq!(read_grant(dir.path()).unwrap(), grant);
        let (read, api) = load(dir.path()).unwrap();
        assert_eq!(read, grant);
        assert_eq!(api.identity().user, "u1");
    }

    /// No test installs a client: a process that isn't a cloud hub leaves
    /// the model token to its caller.
    #[tokio::test]
    async fn without_a_grant_the_caller_picks_the_model_token() {
        assert!(client().is_none());
        assert!(model_token_for("0a1b").await.is_none());
    }

    #[test]
    fn a_cloud_hub_refuses_a_zid_session() {
        assert!(refusal(true).is_some());
        assert_eq!(refusal(false), None);
    }
}
