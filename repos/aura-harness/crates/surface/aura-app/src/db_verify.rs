//! `aura db verify`: compare the copy of every agent's record in Postgres
//! with the local store (`docs/postgres-migration.md`, section 8, phase
//! 3), and the copy of each store moved besides it (phase 5), which is
//! this data dir's own: the one its `.aura-db-writer` names.
//!
//! # Invariants
//!
//! * It writes nothing anywhere. The local store is opened as a RocksDB
//!   secondary ([`crate::local_store::open_secondary`]), so the app may
//!   be running; its log goes to a temporary scratch folder deleted
//!   afterwards. In Postgres the tenant is looked up, never created, and
//!   no writer lease is taken.

use crate::local_store::{open_secondary, KeySource};
use anyhow::Context as _;
use aura_core_auth::Owner;
use aura_db::{DbConfig, Tenant};
use aura_store_db::RocksStore;
use aura_store_shadow::ShadowSync;
pub use aura_store_shadow::{DomainCheck, DomainFinding, Finding, Verification, VerifyReport};
use std::path::{Path, PathBuf};
use std::sync::Arc;

/// What verify says when the user has no org in Postgres.
pub const NO_ORG: &str = "Postgres has nothing of yours yet: your zOS user has no organization \
     there. Run aura with AURA_DB_MODE=shadow first, which copies your records to it.";

/// What verify says without a zOS sign-in.
pub const NO_SIGN_IN: &str = "aura db verify needs a zOS sign-in: your personal organization is \
     whose copy it checks. Sign in with `aura login`.";

/// Compare the local store in `data_dir` with its copy in `config`'s
/// database, for the signed-in zOS user.
///
/// # Errors
/// No zOS sign-in, no org in Postgres, a local store that can't be opened
/// (not encrypted, mid-migration, no key), or a database that can't be
/// reached.
pub async fn verify(data_dir: &Path, config: &DbConfig) -> anyhow::Result<VerifyReport> {
    let auth = aura_auth::AuthManager::new().context("loading sign-in state")?;
    let Owner::Zos { user_id } = auth.owner() else {
        anyhow::bail!("{NO_SIGN_IN}");
    };
    let scratch = tempfile::Builder::new()
        .prefix("aura-db-verify-")
        .tempdir()
        .context("making a scratch folder")?;
    let store = open_local(data_dir, scratch.path()).await?;
    let writer = crate::db_shadow::existing_writer_id(data_dir)
        .await
        .map_err(anyhow::Error::msg)?;
    let pool = aura_db::connect(config).await?;
    let report = verify_with(Arc::clone(&store), data_dir, &pool, &user_id, writer).await;
    pool.close().await;
    // The secondary logs into `scratch`: close it before that goes.
    drop(store);
    drop(scratch);
    report
}

/// [`verify`] on an open store and pool, for zOS user `zos_user`.
async fn verify_with(
    store: Arc<RocksStore>,
    data_dir: &Path,
    pool: &aura_db::PgPool,
    zos_user: &str,
    writer: Option<aura_db::Uuid>,
) -> anyhow::Result<VerifyReport> {
    let tenant: Tenant = aura_db::find_personal_org(pool, zos_user)
        .await?
        .ok_or_else(|| anyhow::anyhow!("{NO_ORG}"))?;
    // A data dir that never synced has no writer id: a fresh one has no
    // rows, so its stores read as not copied yet.
    let writer = writer.unwrap_or_else(aura_db::Uuid::now_v7);
    let domains = crate::db_shadow::domains(&crate::db_shadow::Stores {
        store: &store,
        data_dir,
        secondary: true,
    });
    let sync = ShadowSync::new(store, pool.clone(), tenant)?
        .with_writer(writer)
        .with_domains(domains);
    Ok(sync.verify_all().await)
}

/// The store in `data_dir`, opened as a secondary logging into
/// `scratch`, on a blocking thread.
async fn open_local(data_dir: &Path, scratch: &Path) -> anyhow::Result<Arc<RocksStore>> {
    // Not `resolve_store_path`: it tidies a legacy folder, a write.
    let db_path = data_dir.join("db");
    anyhow::ensure!(
        db_path.join("CURRENT").is_file(),
        "no local store at {}; pass --dir or set AURA_DATA_DIR",
        db_path.display()
    );
    let (data_dir, scratch): (PathBuf, PathBuf) = (data_dir.to_path_buf(), scratch.to_path_buf());
    let store = tokio::task::spawn_blocking(move || {
        let keys = KeySource::existing(&data_dir)?;
        open_secondary(&data_dir, &db_path, &scratch, keys.as_ref())
    })
    .await
    .context("the task opening the database stopped")??;
    Ok(Arc::new(store))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn a_data_dir_without_a_store_is_refused_and_left_empty() {
        let (dir, scratch) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
        let err = open_local(dir.path(), scratch.path())
            .await
            .err()
            .expect("refused");
        assert!(err.to_string().contains("no local store"), "{err}");
        assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 0);
    }

    #[test]
    fn the_refusals_say_what_to_do() {
        assert!(NO_ORG.contains("AURA_DB_MODE=shadow"));
        assert!(NO_SIGN_IN.contains("aura login"));
    }
}
