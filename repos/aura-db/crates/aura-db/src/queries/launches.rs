//! The launch record's statements (`vm_launches`, migration 0012), used by
//! `crate::launches`.

/// The columns of a launch, in the order `crate::launches::LaunchRow`
/// reads them. Kept as a literal in each statement so the tenancy test
/// reads whole statements.
macro_rules! launch_columns {
    () => {
        "id,idempotency_key,member,install,ordinal,machine,generation,node_token_hash,\
         instance,phase,state,lease_owner,lease_until_ms,body"
    };
}

pub(crate) const LAUNCH_BY_KEY: &str = concat!(
    "SELECT ",
    launch_columns!(),
    " FROM vm_launches WHERE org_id = $1 AND user_id = $2 AND idempotency_key = $3"
);

pub(crate) const OPEN_LAUNCH_OF: &str = concat!(
    "SELECT ",
    launch_columns!(),
    " FROM vm_launches WHERE org_id = $1 AND user_id = $2 AND member = $3 \
     AND state NOT IN ('failed','refused')"
);

pub(crate) const INSERT_LAUNCH: &str = "INSERT INTO vm_launches \
    (id,org_id,user_id,idempotency_key,member,install,ordinal,machine,generation,\
     node_token_hash,phase,state,body,lease_until_ms) \
    VALUES ($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11,$12,$13,$14) ON CONFLICT DO NOTHING";

pub(crate) const LAUNCH: &str = concat!(
    "SELECT ",
    launch_columns!(),
    " FROM vm_launches WHERE org_id = $1 AND user_id = $2 AND id = $3"
);

pub(crate) const OPEN_LAUNCHES: &str = concat!(
    "SELECT ",
    launch_columns!(),
    " FROM vm_launches WHERE org_id = $1 AND user_id = $2 \
     AND state NOT IN ('failed','refused') ORDER BY created_at, id"
);

/// Take the lease when it is free, already ours or expired at `$6`.
pub(crate) const LEASE_LAUNCH: &str = concat!(
    "UPDATE vm_launches SET lease_owner = $4, lease_until_ms = $5, updated_at = now() \
     WHERE org_id = $1 AND user_id = $2 AND id = $3 AND state NOT IN ('failed','refused') \
     AND (lease_owner IS NULL OR lease_owner = $4 OR lease_until_ms < $6) \
     AND ($7::bigint IS NULL OR lease_until_ms IS NULL OR lease_until_ms < $7) RETURNING ",
    launch_columns!()
);

/// The one write a phase ends with: only from the phase it ran in, and
/// only while the caller's lease holds at `$10`. The instance can be
/// recorded or confirmed, never replaced.
pub(crate) const SWAP_LAUNCH: &str = "UPDATE vm_launches SET phase = $6, state = $7, \
    instance = COALESCE($8, instance), body = $9, updated_at = now() \
    WHERE org_id = $1 AND user_id = $2 AND id = $3 AND phase = $4 AND lease_owner = $5 \
    AND lease_until_ms >= $10 AND ($8::text IS NULL OR instance IS NULL OR instance = $8)";

pub(crate) const RELEASE_LAUNCH_LEASE: &str = "UPDATE vm_launches SET lease_owner = NULL, \
    updated_at = now() WHERE org_id = $1 AND user_id = $2 AND id = $3 AND lease_owner = $4";

/// Launches mid-way whose lease ended before `$3`: what the sweeper
/// finishes or cleans. Ready and sleeping launches are never stale.
pub(crate) const STALE_LAUNCHES: &str = concat!(
    "SELECT ",
    launch_columns!(),
    " FROM vm_launches WHERE org_id = $1 AND user_id = $2 \
     AND state IN ('running','pending','ready_server','cleanup_pending') \
     AND (lease_until_ms IS NULL OR lease_until_ms < $3) ORDER BY created_at, id"
);

/// Generations with a launch record: an `account_vms` row whose generation
/// is not among them is a legacy row.
pub(crate) const LAUNCH_GENERATIONS: &str =
    "SELECT generation FROM vm_launches WHERE org_id = $1 AND user_id = $2 ORDER BY generation";
