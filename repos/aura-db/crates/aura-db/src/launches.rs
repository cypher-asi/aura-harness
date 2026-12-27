//! The launch record (`vm_launches`, migration 0012): one row per cloud VM
//! launch, advanced by short phases (`repos/aura-harness/docs/cloud-boot/`).
//!
//! # Invariants
//!
//! - A launch and its `account_vms` reservation are written in one
//!   transaction ([`reserve_launch`]), with the same generation, so the old
//!   `/vms` path sees every machine a launch makes.
//! - One open launch per member, and one launch per idempotency key: a
//!   repeated start finds the launch it made ([`Reservation::Existing`]).
//! - A phase writes only through [`swap_launch`]: from the phase it ran in
//!   and while its lease holds, so two requests never both record a phase.
//! - Nothing secret is stored: `node_token_hash` is a hash and `body` is
//!   written by aura-api without secrets.
//!
//! Times are milliseconds of the caller's clock, so tests drive leases
//! without sleeping.

use crate::{queries, tenant::failed, DbError, TenantTx, Uuid};

/// One launch, as stored.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LaunchRow {
    pub id: Uuid,
    pub idempotency_key: String,
    /// The agent's 64-hex id.
    pub member: String,
    pub install: String,
    pub ordinal: i16,
    pub machine: String,
    pub generation: String,
    pub node_token_hash: String,
    /// The provider's instance id, once `create` recorded it.
    pub instance: Option<String>,
    pub phase: String,
    pub state: String,
    pub lease_owner: Option<String>,
    pub lease_until_ms: Option<i64>,
    /// aura-api's JSON: release, plan provider, failure, cleanup, progress.
    pub body: String,
}

type LaunchTuple = (
    Uuid,
    String,
    String,
    String,
    i16,
    String,
    String,
    String,
    Option<String>,
    String,
    String,
    Option<String>,
    Option<i64>,
    String,
);

impl From<LaunchTuple> for LaunchRow {
    fn from(row: LaunchTuple) -> Self {
        let (id, idempotency_key, member, install, ordinal, machine, generation) =
            (row.0, row.1, row.2, row.3, row.4, row.5, row.6);
        Self {
            id,
            idempotency_key,
            member,
            install,
            ordinal,
            machine,
            generation,
            node_token_hash: row.7,
            instance: row.8,
            phase: row.9,
            state: row.10,
            lease_owner: row.11,
            lease_until_ms: row.12,
            body: row.13,
        }
    }
}

/// A launch to record, with its first phase and state.
#[derive(Clone, Debug)]
pub struct NewLaunch {
    pub id: Uuid,
    pub idempotency_key: String,
    pub member: String,
    pub install: String,
    pub ordinal: i16,
    pub machine: String,
    pub generation: String,
    pub node_token_hash: String,
    pub phase: String,
    pub state: String,
    pub body: String,
    /// When the launch was last active, in ms of the caller's clock: the
    /// reserve time, so a sweep leaves a launch just started alone. No
    /// lease owner is written.
    pub lease_until_ms: Option<i64>,
}

/// What [`reserve_launch`] did.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Reservation {
    /// The launch and its reservation were written.
    Created(LaunchRow),
    /// The idempotency key or the member already has this open launch;
    /// nothing was written.
    Existing(LaunchRow),
    /// The ordinal or machine is taken, or the member already holds a
    /// reservation; nothing was written.
    SlotTaken,
}

/// One phase's write: from `expected_phase`, by the lease `owner`, at
/// `now_ms`.
#[derive(Clone, Debug)]
pub struct LaunchSwap<'a> {
    pub id: Uuid,
    pub expected_phase: &'a str,
    pub owner: &'a str,
    pub now_ms: i64,
    pub phase: &'a str,
    pub state: &'a str,
    /// Recorded when given. A later phase can neither clear nor replace it.
    pub instance: Option<&'a str>,
    pub body: &'a str,
}

/// Record `launch` with its `account_vms` reservation, or find the launch
/// its key or member already has. Commit the transaction to keep it.
///
/// # Errors
/// [`DbError`] when the database fails; contention is a [`Reservation`].
pub async fn reserve_launch(tx: &mut TenantTx, launch: &NewLaunch) -> Result<Reservation, DbError> {
    if let Some(found) = existing(tx, launch).await? {
        return Ok(Reservation::Existing(found));
    }
    let slot = crate::VmSlot {
        ordinal: launch.ordinal,
        machine: launch.machine.clone(),
        generation: launch.generation.clone(),
        binding: Some((launch.member.clone(), launch.install.clone())),
    };
    if !crate::reserve_member(tx, &slot).await? {
        // A start for the same member may have committed meanwhile.
        return Ok(existing(tx, launch)
            .await?
            .map_or(Reservation::SlotTaken, Reservation::Existing));
    }
    if insert(tx, launch).await? {
        return match self::launch(tx, launch.id).await? {
            Some(row) => Ok(Reservation::Created(row)),
            None => Err(DbError::Query {
                what: "read the new launch",
                target: "the database".to_string(),
                why: "the launch just written is not visible".to_string(),
            }),
        };
    }
    // Another start won the key or the member after our check: undo our
    // reservation (same generation, ours alone) and report theirs.
    crate::release_vm(tx, &launch.generation).await?;
    Ok(existing(tx, launch)
        .await?
        .map_or(Reservation::SlotTaken, Reservation::Existing))
}

async fn existing(tx: &mut TenantTx, launch: &NewLaunch) -> Result<Option<LaunchRow>, DbError> {
    find_launch(tx, &launch.idempotency_key, &launch.member).await
}

/// The launch a start with `idempotency_key` made, else `member`'s open
/// launch: what a repeated start returns before choosing a slot again.
///
/// # Errors
/// [`DbError`] when the database fails.
pub async fn find_launch(
    tx: &mut TenantTx,
    idempotency_key: &str,
    member: &str,
) -> Result<Option<LaunchRow>, DbError> {
    let t = tx.tenant();
    let by_key = sqlx::query_as::<_, LaunchTuple>(queries::LAUNCH_BY_KEY)
        .bind(t.org_id)
        .bind(t.user_id)
        .bind(idempotency_key)
        .fetch_optional(tx.conn())
        .await
        .map_err(|e| failed("read launch by key", &e))?;
    if let Some(row) = by_key {
        return Ok(Some(row.into()));
    }
    let open = sqlx::query_as::<_, LaunchTuple>(queries::OPEN_LAUNCH_OF)
        .bind(t.org_id)
        .bind(t.user_id)
        .bind(member)
        .fetch_optional(tx.conn())
        .await
        .map_err(|e| failed("read open launch", &e))?;
    Ok(open.map(LaunchRow::from))
}

async fn insert(tx: &mut TenantTx, launch: &NewLaunch) -> Result<bool, DbError> {
    let t = tx.tenant();
    let result = sqlx::query(queries::INSERT_LAUNCH)
        .bind(launch.id)
        .bind(t.org_id)
        .bind(t.user_id)
        .bind(&launch.idempotency_key)
        .bind(&launch.member)
        .bind(&launch.install)
        .bind(launch.ordinal)
        .bind(&launch.machine)
        .bind(&launch.generation)
        .bind(&launch.node_token_hash)
        .bind(&launch.phase)
        .bind(&launch.state)
        .bind(&launch.body)
        .bind(launch.lease_until_ms)
        .execute(tx.conn())
        .await
        .map_err(|e| failed("record launch", &e))?;
    Ok(result.rows_affected() == 1)
}

/// The launch `id`, if this tenant has it.
///
/// # Errors
/// [`DbError`] when the database fails.
pub async fn launch(tx: &mut TenantTx, id: Uuid) -> Result<Option<LaunchRow>, DbError> {
    let t = tx.tenant();
    let row = sqlx::query_as::<_, LaunchTuple>(queries::LAUNCH)
        .bind(t.org_id)
        .bind(t.user_id)
        .bind(id)
        .fetch_optional(tx.conn())
        .await
        .map_err(|e| failed("read launch", &e))?;
    Ok(row.map(LaunchRow::from))
}

/// This tenant's launches that are neither failed nor refused, oldest
/// first.
///
/// # Errors
/// [`DbError`] when the database fails.
pub async fn open_launches(tx: &mut TenantTx) -> Result<Vec<LaunchRow>, DbError> {
    rows(tx, queries::OPEN_LAUNCHES, None, "read open launches").await
}

/// Launches mid-way whose lease ended before `before_ms`, oldest first.
///
/// # Errors
/// [`DbError`] when the database fails.
pub async fn stale_launches(tx: &mut TenantTx, before_ms: i64) -> Result<Vec<LaunchRow>, DbError> {
    rows(
        tx,
        queries::STALE_LAUNCHES,
        Some(before_ms),
        "read stale launches",
    )
    .await
}

async fn rows(
    tx: &mut TenantTx,
    sql: &'static str,
    at_ms: Option<i64>,
    what: &'static str,
) -> Result<Vec<LaunchRow>, DbError> {
    let t = tx.tenant();
    let mut query = sqlx::query_as::<_, LaunchTuple>(sql)
        .bind(t.org_id)
        .bind(t.user_id);
    if let Some(at_ms) = at_ms {
        query = query.bind(at_ms);
    }
    let rows = query
        .fetch_all(tx.conn())
        .await
        .map_err(|e| failed(what, &e))?;
    Ok(rows.into_iter().map(LaunchRow::from).collect())
}

/// Take the launch's lease for `owner` until `until_ms`, when it is free,
/// already `owner`'s or expired at `now_ms`. `None`: another request holds
/// it, or the launch is closed or not this tenant's.
///
/// # Errors
/// [`DbError`] when the database fails.
pub async fn lease_launch(
    tx: &mut TenantTx,
    id: Uuid,
    owner: &str,
    now_ms: i64,
    until_ms: i64,
) -> Result<Option<LaunchRow>, DbError> {
    lease_launch_if_idle(tx, id, owner, now_ms, until_ms, None).await
}

/// Acquire the lease only if the last activity is still before the sweep
/// cutoff. Releasing a lease early preserves that activity timestamp.
///
/// # Errors
/// [`DbError`] when the database fails.
pub async fn lease_launch_if_idle(
    tx: &mut TenantTx,
    id: Uuid,
    owner: &str,
    now_ms: i64,
    until_ms: i64,
    before_ms: Option<i64>,
) -> Result<Option<LaunchRow>, DbError> {
    let t = tx.tenant();
    let row = sqlx::query_as::<_, LaunchTuple>(queries::LEASE_LAUNCH)
        .bind(t.org_id)
        .bind(t.user_id)
        .bind(id)
        .bind(owner)
        .bind(until_ms)
        .bind(now_ms)
        .bind(before_ms)
        .fetch_optional(tx.conn())
        .await
        .map_err(|e| failed("lease launch", &e))?;
    Ok(row.map(LaunchRow::from))
}

/// Record a phase's result. A phase, lease or recorded instance mismatch
/// returns `false` with no change.
///
/// # Errors
/// [`DbError`] when the database fails.
pub async fn swap_launch(tx: &mut TenantTx, swap: &LaunchSwap<'_>) -> Result<bool, DbError> {
    let t = tx.tenant();
    let result = sqlx::query(queries::SWAP_LAUNCH)
        .bind(t.org_id)
        .bind(t.user_id)
        .bind(swap.id)
        .bind(swap.expected_phase)
        .bind(swap.owner)
        .bind(swap.phase)
        .bind(swap.state)
        .bind(swap.instance)
        .bind(swap.body)
        .bind(swap.now_ms)
        .execute(tx.conn())
        .await
        .map_err(|e| failed("record launch phase", &e))?;
    Ok(result.rows_affected() == 1)
}

/// Give the lease back early. `false` when `owner` did not hold it.
///
/// # Errors
/// [`DbError`] when the database fails.
pub async fn release_launch_lease(
    tx: &mut TenantTx,
    id: Uuid,
    owner: &str,
) -> Result<bool, DbError> {
    let t = tx.tenant();
    let result = sqlx::query(queries::RELEASE_LAUNCH_LEASE)
        .bind(t.org_id)
        .bind(t.user_id)
        .bind(id)
        .bind(owner)
        .execute(tx.conn())
        .await
        .map_err(|e| failed("release launch lease", &e))?;
    Ok(result.rows_affected() == 1)
}

/// The generations this tenant has launch records for. An `account_vms`
/// row whose generation is missing here is a legacy row: never claimed,
/// re-enrolled or swept (README, section 6).
///
/// # Errors
/// [`DbError`] when the database fails.
pub async fn launch_generations(tx: &mut TenantTx) -> Result<Vec<String>, DbError> {
    let t = tx.tenant();
    sqlx::query_scalar(queries::LAUNCH_GENERATIONS)
        .bind(t.org_id)
        .bind(t.user_id)
        .fetch_all(tx.conn())
        .await
        .map_err(|e| failed("read launch generations", &e))
}
