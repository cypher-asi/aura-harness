//! Shadow mode (`AURA_DB_MODE=shadow`): copy the local record to Postgres
//! in the background while everything is still written and read locally
//! (`docs/postgres-migration.md`, section 8, phase 2). Read mode
//! (`AURA_DB_MODE=read`, phase 3) does the same, and the app's record
//! reads come from that copy where the sync has verified it, through a
//! [`PgReads`] that falls back to the local store on any error. Primary
//! mode (`AURA_DB_MODE=primary`, phase 4) is read mode once the copy
//! verifies clean, with Postgres the record's truth: see [`primary`].
//!
//! Started once per process, after the store and the sign-in state are
//! known. It never blocks the app: every failure (no `DATABASE_URL`, no
//! zOS sign-in, Postgres down) logs once and leaves the app as in `off`.
//! The sync retries setup every [`RETRY`] until it connects; until then
//! read and primary modes read locally, and primary doesn't gate writes.

mod primary;
mod writer;

pub(crate) use writer::existing_writer_id;

use aura_core_auth::Owner;
use aura_db::Tenant;
use aura_db::{DbConfig, DbMode};
use aura_store_db::{ReadStore, RocksStore};
use aura_store_shadow::{CheckedHeads, Domain, PgReads, ShadowSync};
use aura_ui::UiCommand;
use std::path::{Path, PathBuf};
use std::sync::{Arc, OnceLock};
use std::time::Duration;
use tokio::sync::{mpsc, watch};

/// How often a running sync looks for new entries.
const EVERY: Duration = Duration::from_secs(5);

/// How long setup waits before trying again after a failure.
const RETRY: Duration = Duration::from_secs(60);

/// Stops the sync when sent `true` or dropped; held for the process.
static STOP: OnceLock<watch::Sender<bool>> = OnceLock::new();

/// Why the mode won't start, or `None` when it should.
fn refusal(mode: Result<DbMode, aura_db::DbError>, url_set: bool, owner: &Owner) -> Option<String> {
    let mode = match mode {
        Err(err) => return Some(err.to_string()),
        Ok(DbMode::Off) => return None,
        Ok(mode) => mode.name(),
    };
    if !url_set {
        return Some(format!("AURA_DB_MODE={mode}, but DATABASE_URL is not set"));
    }
    matches!(owner, Owner::Local)
        .then(|| format!("AURA_DB_MODE={mode} needs a zOS sign-in: its organization is the tenant"))
}

/// What [`start`] needs besides the store and the sign-in.
pub(crate) struct Surroundings<'a> {
    /// The store's data dir, where the writer id is kept
    pub data_dir: &'a Path,
    /// Where warnings and the header's sync line go
    pub ui: &'a mpsc::Sender<UiCommand>,
}

/// Everything the background task runs with.
struct Run {
    mode: DbMode,
    store: Arc<RocksStore>,
    config: DbConfig,
    zos_user: String,
    data_dir: PathBuf,
    ui: mpsc::Sender<UiCommand>,
    reads: Option<Arc<PgReads>>,
    stopped: watch::Receiver<bool>,
}

/// Start shadow, read or primary mode for `store` as `owner`. Shadow is
/// the default; `AURA_DB_MODE=off` starts nothing. In read and primary modes,
/// returns the store the app should read agents' records with; it reads
/// locally until the sync is set up.
pub(crate) fn start(
    store: &Arc<RocksStore>,
    owner: &Owner,
    around: &Surroundings<'_>,
) -> Option<Arc<dyn ReadStore>> {
    let mode = DbMode::from_env();
    if matches!(mode, Ok(DbMode::Off)) {
        return None;
    }
    let wanted = mode.as_ref().ok().copied();
    let config = DbConfig::from_env();
    let url_set = matches!(config, Ok(Some(_)));
    if let Some(why) = refusal(mode, url_set, owner) {
        // The default is shadow. With no database or no sign-in it simply
        // does not start; a mode the process set still says why.
        if DbMode::is_set() {
            tracing::warn!(%why, "Postgres shadow mode is off");
        }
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
    let run = Run {
        mode,
        store: Arc::clone(store),
        config,
        zos_user: user_id.clone(),
        data_dir: around.data_dir.to_path_buf(),
        ui: around.ui.clone(),
        reads: reads.clone(),
        stopped,
    };
    tokio::spawn(run.until_stopped());
    reads.map(|reads| reads as Arc<dyn ReadStore>)
}

/// Read mode's reader of `store`, not connected yet.
fn reader(store: &Arc<RocksStore>) -> Option<Arc<PgReads>> {
    PgReads::new(Arc::clone(store), CheckedHeads::default())
        .inspect_err(|why| tracing::warn!(%why, "Postgres reads are off; reading locally"))
        .ok()
        .map(Arc::new)
}

impl Run {
    /// Connect, find the tenant, connect the reader if there is one, enter
    /// primary if asked and verified, then sync until stopped; retry setup
    /// on failure.
    async fn until_stopped(self) {
        loop {
            match self.setup().await {
                Ok((sync, tenant)) => {
                    let database = self.config.url.redacted();
                    tracing::info!(%database, mode = self.mode.name(), "Postgres shadow sync started");
                    let sync = match &self.reads {
                        Some(reads) => {
                            connect_reader(reads, tenant, &self.config);
                            sync.with_checked(reads.checked().clone())
                        }
                        None => sync,
                    };
                    let sync = if self.mode.is_primary() {
                        primary::enter(sync, &self.store, &self.ui, &self.stopped).await
                    } else {
                        sync
                    };
                    sync.run(EVERY, self.stopped).await;
                    return;
                }
                Err(why) => {
                    tracing::warn!(%why, "Postgres shadow sync couldn't start; retrying in a minute");
                    tokio::time::sleep(RETRY).await;
                    if *self.stopped.borrow() {
                        return;
                    }
                }
            }
        }
    }

    async fn setup(&self) -> Result<(ShadowSync, Tenant), String> {
        let writer = writer::writer_id(&self.data_dir).await?;
        let pool = aura_db::connect(&self.config)
            .await
            .map_err(|e| e.to_string())?;
        let tenant = aura_db::ensure_personal_org(&pool, &self.zos_user)
            .await
            .map_err(|e| e.to_string())?;
        let sync = ShadowSync::new(Arc::clone(&self.store), pool, tenant)
            .map_err(|e| e.to_string())?
            .with_writer(writer)
            .with_domains(domains(&self.store, &self.data_dir, false));
        Ok((sync, tenant))
    }
}

/// The stores copied besides the record, in section 7's order
/// (`docs/postgres-migration.md`, phase 5), of `store` and the files of
/// its data dir `data_dir`; `secondary` when it is opened as a RocksDB
/// secondary (`aura db verify`).
pub(crate) fn domains(
    store: &Arc<RocksStore>,
    data_dir: &Path,
    secondary: bool,
) -> Vec<Arc<dyn Domain>> {
    use aura_store_shadow as shadow;
    let registry = if secondary {
        shadow::Registry::secondary(Arc::clone(store))
    } else {
        shadow::Registry::new(Arc::clone(store))
    };
    // One slot per store, sorted by code (`aura_db::Table`). A store adds
    // its line under its own slot's comment, naming its domain through
    // `shadow::`, and changes no other line, so stores landing in
    // parallel merge cleanly.
    vec![
        // 1-3: registry
        Arc::new(registry),
        // 4-5: agent settings
        Arc::new(shadow::Families::settings(Arc::clone(store))),
        // 6: memories
        Arc::new(shadow::Memories::new(Arc::clone(store))),
        // 7-9: channels
        Arc::new(shadow::Channels::new(Arc::clone(store))),
        // 10-12: workflows
        Arc::new(shadow::Workflows::new(Arc::clone(store))),
        // 13-14: process history and approval rules
        Arc::new(shadow::HistoryAndRules::new(data_dir)),
        // 15: owed reports
        Arc::new(shadow::OwedReports::of_store(store)),
        // 16-17: integrations
        Arc::new(shadow::Integrations::new(store, data_dir)),
        // 18-19: Gate's learning data
        Arc::new(shadow::GateLearning::of_store(store)),
        // 20-21: sessions and chat notes
        Arc::new(shadow::Sessions::new(store, data_dir)),
        // 22: file checkpoints
        Arc::new(shadow::FileCheckpointMeta::of_store(store)),
        // 25-27: cloud state
        Arc::new(shadow::CloudState::in_dir(crate::event_loop::cloud_home())),
        // 40-41: merge queue
        Arc::new(shadow::MergeQueues::new(Arc::clone(store), secondary)),
        // 110-112: traces
        Arc::new(shadow::Traces::new(Arc::clone(store), |entry| {
            serde_json::to_vec(&aura_agent_trace::RecordRow::from_entry(entry)).ok()
        })),
    ]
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
    fn read_and_primary_need_what_shadow_needs_and_say_their_names() {
        for mode in [DbMode::Read, DbMode::Primary] {
            let no_url = refusal(Ok(mode), false, &zos()).unwrap();
            assert!(
                no_url.contains(&format!("AURA_DB_MODE={}", mode.name())),
                "{no_url}"
            );
            let local = refusal(Ok(mode), true, &Owner::Local).unwrap();
            assert!(local.contains("zOS sign-in"), "{local}");
            assert_eq!(refusal(Ok(mode), true, &zos()), None);
        }
    }

    #[test]
    fn a_bad_mode_is_reported() {
        let bad = refusal(DbMode::parse(Some("primry")), true, &zos()).unwrap();
        assert!(bad.contains("AURA_DB_MODE"), "{bad}");
    }
}
