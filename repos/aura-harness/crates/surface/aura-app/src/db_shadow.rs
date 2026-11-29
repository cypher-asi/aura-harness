//! Shadow mode (`AURA_DB_MODE=shadow`): copy the local record to Postgres
//! in the background while everything is still written and read locally
//! (`docs/postgres-migration.md`, section 8, phase 2).
//!
//! Started once per process, after the store and the sign-in state are
//! known. It never blocks the app: every failure (no `DATABASE_URL`, no
//! zOS sign-in, Postgres down) logs once and leaves the app as in `off`.
//! The sync retries setup every [`RETRY`] until it connects.

use aura_core_auth::Owner;
use aura_db::{DbConfig, DbMode};
use aura_store_db::RocksStore;
use aura_store_shadow::ShadowSync;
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
    match mode {
        Err(err) => Some(err.to_string()),
        Ok(DbMode::Off) => None,
        Ok(DbMode::Shadow) if !url_set => {
            Some("AURA_DB_MODE=shadow, but DATABASE_URL is not set".to_string())
        }
        Ok(DbMode::Shadow) if matches!(owner, Owner::Local) => Some(
            "AURA_DB_MODE=shadow needs a zOS sign-in: its organization is the tenant".to_string(),
        ),
        Ok(DbMode::Shadow) => None,
    }
}

/// Start shadow mode for `store` as `owner`, if `AURA_DB_MODE` asks for
/// it and it can run. Returns whether a sync was started.
pub(crate) fn start(store: &Arc<RocksStore>, owner: &Owner) -> bool {
    let mode = DbMode::from_env();
    if matches!(mode, Ok(DbMode::Off)) {
        return false;
    }
    let config = DbConfig::from_env();
    let url_set = matches!(config, Ok(Some(_)));
    if let Some(why) = refusal(mode, url_set, owner) {
        tracing::warn!(%why, "Postgres shadow mode is off");
        return false;
    }
    let (Ok(Some(config)), Owner::Zos { user_id }) = (config, owner) else {
        return false;
    };
    let (stop, stopped) = watch::channel(false);
    if STOP.set(stop).is_err() {
        return false;
    }
    let (store, zos_user) = (Arc::clone(store), user_id.clone());
    tokio::spawn(run(store, config, zos_user, stopped));
    true
}

/// Connect, find the tenant, then sync until stopped; retry setup on
/// failure.
async fn run(
    store: Arc<RocksStore>,
    config: DbConfig,
    zos_user: String,
    stopped: watch::Receiver<bool>,
) {
    loop {
        match setup(&store, &config, &zos_user).await {
            Ok(sync) => {
                tracing::info!(database = %config.url.redacted(), "Postgres shadow sync started");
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
) -> Result<ShadowSync, String> {
    let pool = aura_db::connect(config).await.map_err(|e| e.to_string())?;
    let tenant = aura_db::ensure_personal_org(&pool, zos_user)
        .await
        .map_err(|e| e.to_string())?;
    ShadowSync::new(Arc::clone(store), pool, tenant).map_err(|e| e.to_string())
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
    fn a_bad_mode_is_reported() {
        let bad = refusal(DbMode::parse(Some("primary")), true, &zos()).unwrap();
        assert!(bad.contains("AURA_DB_MODE"), "{bad}");
    }
}
