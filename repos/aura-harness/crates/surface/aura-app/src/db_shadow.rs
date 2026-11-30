//! Shadow mode (`AURA_DB_MODE=shadow`): copy the local record to Postgres
//! in the background while everything is still written and read locally
//! (`docs/postgres-migration.md`, section 8, phase 2). Read mode
//! (`AURA_DB_MODE=read`, phase 3) does the same, and the app's record
//! reads come from that copy where the sync has verified it, through a
//! [`PgReads`] that falls back to the local store on any error.
//!
//! Started once per process, after the store and the sign-in state are
//! known. It never blocks the app: every failure (no `DATABASE_URL`, no
//! zOS sign-in, Postgres down) logs once and leaves the app as in `off`.
//! The sync retries setup every [`RETRY`] until it connects; until then
//! read mode reads locally.

use aura_core_auth::Owner;
use aura_db::Tenant;
use aura_db::{DbConfig, DbMode};
use aura_store_db::{ReadStore, RocksStore};
use aura_store_shadow::{CheckedHeads, PgReads, ShadowSync};
use std::sync::{Arc, OnceLock};
use std::time::Duration;
use tokio::sync::watch;

/// How often a running sync looks for new entries.
const EVERY: Duration = Duration::from_secs(5);

/// How long setup waits before trying again after a failure.
const RETRY: Duration = Duration::from_secs(60);

/// Stops the sync when sent `true` or dropped; held for the process.
static STOP: OnceLock<watch::Sender<bool>> = OnceLock::new();

/// Why shadow mode won't start, or `None` when it should.
fn refusal(mode: Result<DbMode, aura_db::DbError>, url_set: bool, owner: &Owner) -> Option<String> {
    let mode = match mode {
        Err(err) => return Some(err.to_string()),
        Ok(DbMode::Off) => return None,
        Ok(DbMode::Shadow) => "shadow",
        Ok(DbMode::Read) => "read",
    };
    if !url_set {
        return Some(format!("AURA_DB_MODE={mode}, but DATABASE_URL is not set"));
    }
    matches!(owner, Owner::Local)
        .then(|| format!("AURA_DB_MODE={mode} needs a zOS sign-in: its organization is the tenant"))
}

/// Start shadow or read mode for `store` as `owner`, if `AURA_DB_MODE`
/// asks for it and it can run. In read mode, returns the store the app
/// should read agents' records with; it reads locally until the sync is
/// set up.
pub(crate) fn start(store: &Arc<RocksStore>, owner: &Owner) -> Option<Arc<dyn ReadStore>> {
    let mode = DbMode::from_env();
    if matches!(mode, Ok(DbMode::Off)) {
        return None;
    }
    let wanted = mode.as_ref().ok().copied();
    let config = DbConfig::from_env();
    let url_set = matches!(config, Ok(Some(_)));
    if let Some(why) = refusal(mode, url_set, owner) {
        tracing::warn!(%why, "Postgres shadow mode is off");
        return None;
    }
    let (Some(mode), Ok(Some(config)), Owner::Zos { user_id }) = (wanted, config, owner) else {
        return None;
    };
    let reads = mode.reads().then(|| reader(store)).flatten();
    let (stop, stopped) = watch::channel(false);
    if STOP.set(stop).is_err() {
        return None;
    }
    let (store, zos_user) = (Arc::clone(store), user_id.clone());
    tokio::spawn(run(store, config, zos_user, reads.clone(), stopped));
    reads.map(|reads| reads as Arc<dyn ReadStore>)
}

/// Read mode's reader of `store`, not connected yet.
fn reader(store: &Arc<RocksStore>) -> Option<Arc<PgReads>> {
    PgReads::new(Arc::clone(store), CheckedHeads::default())
        .inspect_err(|why| tracing::warn!(%why, "Postgres reads are off; reading locally"))
        .ok()
        .map(Arc::new)
}

/// Connect, find the tenant, connect the reader if there is one, then
/// sync until stopped; retry setup on failure.
async fn run(
    store: Arc<RocksStore>,
    config: DbConfig,
    zos_user: String,
    reads: Option<Arc<PgReads>>,
    stopped: watch::Receiver<bool>,
) {
    loop {
        match setup(&store, &config, &zos_user).await {
            Ok((sync, tenant)) => {
                tracing::info!(database = %config.url.redacted(), "Postgres shadow sync started");
                let sync = match &reads {
                    Some(reads) => {
                        connect_reader(reads, tenant, &config);
                        sync.with_checked(reads.checked().clone())
                    }
                    None => sync,
                };
                sync.run(EVERY, stopped).await;
                return;
            }
            Err(why) => {
                tracing::warn!(%why, "Postgres shadow sync couldn't start; retrying in a minute");
                tokio::time::sleep(RETRY).await;
                if *stopped.borrow() {
                    return;
                }
            }
        }
    }
}

async fn setup(
    store: &Arc<RocksStore>,
    config: &DbConfig,
    zos_user: &str,
) -> Result<(ShadowSync, Tenant), String> {
    let pool = aura_db::connect(config).await.map_err(|e| e.to_string())?;
    let tenant = aura_db::ensure_personal_org(&pool, zos_user)
        .await
        .map_err(|e| e.to_string())?;
    let sync = ShadowSync::new(Arc::clone(store), pool, tenant).map_err(|e| e.to_string())?;
    Ok((sync, tenant))
}

/// Start `reads`' own connection, on its thread, as `tenant`. A failure
/// leaves it reading locally, and says so there.
fn connect_reader(reads: &PgReads, tenant: Tenant, config: &DbConfig) {
    let config = config.clone();
    let started = reads.connect(
        tenant,
        move || async move { aura_db::connect(&config).await },
    );
    match started {
        Ok(_) => tracing::info!("Postgres record reads are on, for entries verified this run"),
        Err(why) => tracing::warn!(%why, "Postgres reads couldn't start; reading locally"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn zos() -> Owner {
        Owner::Zos {
            user_id: "u1".to_string(),
        }
    }

    #[test]
    fn off_starts_nothing_and_says_nothing() {
        assert_eq!(refusal(Ok(DbMode::Off), false, &Owner::Local), None);
    }

    #[test]
    fn shadow_needs_a_url_and_a_zos_sign_in() {
        let no_url = refusal(Ok(DbMode::Shadow), false, &zos()).unwrap();
        assert!(no_url.contains("DATABASE_URL"), "{no_url}");
        let local = refusal(Ok(DbMode::Shadow), true, &Owner::Local).unwrap();
        assert!(local.contains("zOS sign-in"), "{local}");
        assert_eq!(refusal(Ok(DbMode::Shadow), true, &zos()), None);
    }

    #[test]
    fn read_needs_what_shadow_needs_and_says_its_name() {
        let no_url = refusal(Ok(DbMode::Read), false, &zos()).unwrap();
        assert!(no_url.contains("AURA_DB_MODE=read"), "{no_url}");
        let local = refusal(Ok(DbMode::Read), true, &Owner::Local).unwrap();
        assert!(local.contains("zOS sign-in"), "{local}");
        assert_eq!(refusal(Ok(DbMode::Read), true, &zos()), None);
    }

    #[test]
    fn a_bad_mode_is_reported() {
        let bad = refusal(DbMode::parse(Some("primary")), true, &zos()).unwrap();
        assert!(bad.contains("AURA_DB_MODE"), "{bad}");
    }
}
