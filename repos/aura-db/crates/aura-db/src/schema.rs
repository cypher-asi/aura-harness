//! The schema: aura-db's versioned migrations, applied by [`migrate`] (an
//! operator's `aura db migrate`) or by [`migrate_serialized`] (a service
//! bringing its own database up to date as it starts serving).
//!
//! Both record what they ran in sqlx's `_sqlx_migrations`, the same way,
//! so either can follow the other.
//!
//! # Invariants
//!
//! - Only the files in `migrations/` run, in order, each at most once; a
//!   migration already applied with another checksum, or left dirty, is
//!   an error and is never rewritten.
//! - [`migrate_serialized`] runs as one transaction holding a
//!   transaction-scoped advisory lock, so many runners at once apply each
//!   migration once, even through a transaction-mode pooler (PgBouncer,
//!   Neon's `-pooler` host), where a session lock taken by one statement
//!   may be released on another server connection and leak. All of it
//!   commits or none of it does.
//! - Neither returns the database's message in [`DbError::Query`]'s
//!   `what`: that names the step, and `why` (for logs) holds the rest.

use crate::error::describe;
use crate::queries;
use crate::tenant::failed;
use crate::{DbError, PgPool};
use sqlx::migrate::{MigrateError, Migration, MigrationType, Migrator};
use std::borrow::Cow;
use std::collections::HashMap;

/// Every migration in `migrations/`, embedded at build time.
static MIGRATOR: Migrator = Migrator {
    migrations: Cow::Borrowed(include!(concat!(env!("OUT_DIR"), "/migrations.rs"))),
    ..Migrator::DEFAULT
};

/// The same migrations, run without sqlx's session lock: the caller holds
/// a transaction-scoped one instead.
static UNLOCKED: Migrator = Migrator {
    migrations: Cow::Borrowed(include!(concat!(env!("OUT_DIR"), "/migrations.rs"))),
    locking: false,
    ..Migrator::DEFAULT
};

/// The advisory lock key every [`migrate_serialized`] takes ("auradbmg").
const LOCK_KEY: i64 = 0x6175_7261_6462_6d67;

/// SQLSTATE `insufficient_privilege`.
const NO_PRIVILEGE: &str = "42501";

/// What `what` says when the role may not change the schema.
pub const NO_CREATE_PRIVILEGE: &str = "migrate: the database role can't create tables";

/// What [`migrate_serialized`] found or did.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SchemaState {
    /// Every migration was already applied.
    Current,
    /// This many were applied now.
    Migrated { applied: usize },
    /// The role can't read `_sqlx_migrations`, so it can't change the
    /// schema either: whoever owns the database keeps it up to date.
    Unverified,
}

/// The applied schema: run every migration in `migrations/` that `pool`'s
/// database doesn't have yet, in order, each in its own transaction.
/// Returns the latest version.
///
/// # Errors
/// [`DbError::Query`] when a migration fails; the ones before it stay.
pub async fn migrate(pool: &PgPool) -> Result<i64, DbError> {
    MIGRATOR.run(pool).await.map_err(|err| DbError::Query {
        what: "migrate",
        target: "the database".to_string(),
        why: err.to_string(),
    })?;
    Ok(latest_version())
}

/// The schema brought up to date safely while other runners may do the
/// same: for a service that migrates its own database as it serves.
///
/// First, without a lock or any DDL, it reads `_sqlx_migrations`; when
/// every migration is there with its checksum it is done, so an
/// up-to-date database needs no CREATE privilege. Otherwise one
/// transaction takes `pg_advisory_xact_lock`, applies what is still
/// missing, and commits. Runners that wait on the lock then find nothing
/// left to do. A wait is bounded by the connection's statement timeout.
///
/// # Errors
/// [`DbError::Query`] when it can't migrate, with `what` set to
/// [`NO_CREATE_PRIVILEGE`] when the role may not create tables;
/// [`DbError::Connect`] when no connection can be had. Nothing is
/// applied on error.
pub async fn migrate_serialized(pool: &PgPool) -> Result<SchemaState, DbError> {
    if MIGRATOR.iter().any(|m| m.no_tx) {
        return Err(query_error(
            "migrate: a migration can't run in a transaction",
            "a migration is marked no-transaction".to_string(),
        ));
    }
    let mut conn = pool.acquire().await.map_err(|e| failed("migrate", &e))?;
    match pending(&mut conn).await {
        Ok(0) => return Ok(SchemaState::Current),
        Ok(_) => {}
        Err(err) if is_code(&err, NO_PRIVILEGE) => {
            tracing::warn!(why = %describe(&err), "can't read the applied migrations");
            return Ok(SchemaState::Unverified);
        }
        Err(err) => return Err(migrate_error(&MigrateError::Execute(err))),
    }
    drop(conn);
    let mut tx = pool.begin().await.map_err(|e| failed("migrate", &e))?;
    sqlx::query(queries::MIGRATION_LOCK)
        .bind(LOCK_KEY)
        .execute(&mut *tx)
        .await
        .map_err(|e| migrate_error(&MigrateError::Execute(e)))?;
    let applied = pending(&mut tx)
        .await
        .map_err(|e| migrate_error(&MigrateError::Execute(e)))?;
    if applied > 0 {
        UNLOCKED
            .run_direct(&mut *tx)
            .await
            .map_err(|e| migrate_error(&e))?;
    }
    tx.commit()
        .await
        .map_err(|e| migrate_error(&MigrateError::Execute(e)))?;
    if applied == 0 {
        return Ok(SchemaState::Current);
    }
    tracing::info!(applied, version = latest_version(), "migrated the schema");
    Ok(SchemaState::Migrated { applied })
}

/// How many migrations `conn`'s database lacks, or has with another
/// checksum (which `run_direct` then refuses).
async fn pending(conn: &mut sqlx::PgConnection) -> Result<usize, sqlx::Error> {
    let exists: bool = sqlx::query_scalar(queries::MIGRATIONS_TABLE_EXISTS)
        .fetch_one(&mut *conn)
        .await?;
    let applied: HashMap<i64, Vec<u8>> = if exists {
        sqlx::query_as::<_, (i64, Vec<u8>)>(queries::APPLIED_MIGRATIONS)
            .fetch_all(&mut *conn)
            .await?
            .into_iter()
            .collect()
    } else {
        HashMap::new()
    };
    Ok(up_migrations()
        .filter(|m| applied.get(&m.version).map(Vec::as_slice) != Some(&*m.checksum))
        .count())
}

fn up_migrations() -> impl Iterator<Item = &'static Migration> {
    MIGRATOR
        .iter()
        .filter(|m| !matches!(m.migration_type, MigrationType::ReversibleDown))
}

fn latest_version() -> i64 {
    up_migrations().map(|m| m.version).max().unwrap_or(0)
}

/// `err` as a [`DbError`] whose `what` says plainly what went wrong.
fn migrate_error(err: &MigrateError) -> DbError {
    let what = match err {
        MigrateError::Execute(e) | MigrateError::ExecuteMigration(e, _) => {
            if is_code(e, NO_PRIVILEGE) {
                NO_CREATE_PRIVILEGE
            } else if is_code(e, "57014") || is_code(e, "55P03") {
                "migrate: timed out waiting for the database"
            } else {
                "migrate"
            }
        }
        MigrateError::VersionMismatch(_) | MigrateError::Dirty(_) => {
            "migrate: the applied schema differs from this build's"
        }
        _ => "migrate",
    };
    query_error(what, err.to_string())
}

fn query_error(what: &'static str, why: String) -> DbError {
    DbError::Query {
        what,
        target: "the database".to_string(),
        why,
    }
}

fn is_code(err: &sqlx::Error, code: &str) -> bool {
    matches!(err, sqlx::Error::Database(e) if e.code().as_deref() == Some(code))
}
