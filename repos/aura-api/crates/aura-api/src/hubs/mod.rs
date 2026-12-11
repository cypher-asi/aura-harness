//! [`Hubs`]: where each user's hub is (`repos/aura-harness/docs/
//! aura-in-the-cloud.md` section 4, "Identity to hub").
//!
//! A user has at most one hub per org: the laptop's (`local`) or a cloud
//! machine's (`cloud`). Devices find it with `GET /v1/hub`, a cloud hub
//! registers itself with its own zID session and calls a heartbeat every
//! minute. aura-api keeps where the hub is and how to check it (its
//! domain, wire version and X25519 public key), never its keys or tokens.
//!
//! # Storage
//!
//! One row of aura-db's `keyed_rows` per user and org, under table code
//! [`HUBS`] (listed in [`aura_db::ASSIGNED`]), key = the user's id, body =
//! the [`HubRecord`] as JSON, written by aura-api as one writer,
//! [`HUB_WRITER`]. One key per user is what makes "one hub per user per
//! org" hold, and the table's row-level security keeps every other
//! tenant's row out of reach. A table of its own (with columns to query
//! by) can come later; nothing queries across hubs today.
//!
//! # Invariants
//!
//! - A live hub (see [`is_live`]) is changed only by itself: a token of
//!   the same zID `session_id` (taken from the token, never the body), or
//!   for a local hub its own device, and only with a sign-in under 10
//!   minutes old. Any other registration of a live hub is refused
//!   ([`decide`]), so a token that echoes the hub's `session_id` can't
//!   steer devices to another machine. A hub that is `activating`,
//!   `retired` or silent for [`STALE_AFTER_MS`] may be replaced by any
//!   sign-in of its user.
//! - Retiring a live hub needs the same fresh sign-in.
//! - Ids, keys and names are checked before they are kept ([`check`]).

mod memory;

pub use memory::MemoryHubs;

use async_trait::async_trait;
use aura_db::{DbError, KeyedRow, PgPool, Table, Tenant, TenantTx, Uuid};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

/// The table of hubs.
pub const HUBS: Table = Table::new(52, "hubs");

/// The `writer_id` of every hub row: aura-api itself.
pub const HUB_WRITER: Uuid = Uuid::from_u128(0x6175_7261_2d61_7069_2d68_7562_7300_0001);

/// A hub whose last heartbeat is this old may be replaced.
pub const STALE_AFTER_MS: i64 = 10 * 60 * 1000;

/// Where a hub runs.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum HubKind {
    /// On a device: the desktop app's own hub
    Local,
    /// On a boxd machine of the user's
    Cloud,
}

/// Where a hub stands.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum HubState {
    /// Being set up: its machine is made, its session not handed over yet
    Activating,
    /// Running: clients attach to it
    Active,
    /// Its state moves to or from another hub (`aura cloud move`)
    Moving,
    /// Given up; a new hub may take its place
    Retired,
}

/// What a hub registers: everything about it but its id and times.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Registration {
    pub kind: HubKind,
    pub state: HubState,
    /// The device a local hub runs on
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub device_id: Option<String>,
    /// The boxd machine a cloud hub runs on, and its region
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub machine: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub region: Option<String>,
    /// Its node's domain, which clients open the WSS door at
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub domain: Option<String>,
    /// The UI wire protocol it speaks
    #[serde(default)]
    pub wire_version: u32,
    /// Its X25519 public key, 64 lowercase hex, for sealed handoffs
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub public_key: Option<String>,
    /// The zID session that registered it: the token's, never the body's
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub session_id: Option<String>,
}

/// A user's hub as kept.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HubRecord {
    pub hub_id: Uuid,
    #[serde(flatten)]
    pub registration: Registration,
    /// When it was first registered, and last heard from, in ms since the
    /// epoch
    pub created_at_ms: i64,
    pub last_seen_at_ms: i64,
}

/// Why a registration was refused.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum Refusal {
    /// It isn't well formed.
    #[error("{0}")]
    Invalid(&'static str),
    /// Another hub is live: only it may replace itself.
    #[error("another hub is live for this account; retire it or let it register itself")]
    Taken,
    /// Changing a live hub needs a recent sign-in, and this one is older.
    #[error("sign in again: changing a live hub needs a sign-in under 10 minutes old")]
    NotFresh,
}

/// Who registers: the zID session of their token, and whether they signed
/// in recently enough to change a live hub.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Registrant<'a> {
    /// The token's `session_id`; the record keeps this, never the body's.
    pub session_id: Option<&'a str>,
    /// Whether the sign-in is under [`crate::auth::FRESH_SIGN_IN_SECS`]
    /// old.
    pub fresh: bool,
}

/// Whether `hub` is live at `now_ms`: active or moving, and heard from in
/// the last [`STALE_AFTER_MS`]. Only a live hub is guarded; any other may
/// be replaced or retired by any sign-in of its user.
#[must_use]
pub fn is_live(hub: &HubRecord, now_ms: i64) -> bool {
    !matches!(
        hub.registration.state,
        HubState::Activating | HubState::Retired
    ) && now_ms.saturating_sub(hub.last_seen_at_ms) <= STALE_AFTER_MS
}

/// The record `registration` makes when `registrant` sends it, given the
/// hub kept now (`current`) and the time; refused when it may not replace
/// it.
///
/// The record's `session_id` is always the registrant's, whatever the
/// body says, so a hub is "the same" only for a token of its own
/// session. A live hub is changed only by its own session (or, for a
/// local hub, its own device) with a fresh sign-in.
///
/// # Errors
/// [`Refusal`] when it isn't well formed, the hub there is live and
/// another's, or it is live and the sign-in isn't fresh.
pub fn decide(
    current: Option<&HubRecord>,
    mut registration: Registration,
    registrant: Registrant<'_>,
    now_ms: i64,
) -> Result<HubRecord, Refusal> {
    registration.session_id = registrant.session_id.map(str::to_string);
    check(&registration)?;
    let Some(current) = current else {
        return Ok(fresh(registration, now_ms));
    };
    let same = registration.session_id.is_some()
        && registration.session_id == current.registration.session_id;
    let same_device = registration.kind == HubKind::Local
        && current.registration.kind == HubKind::Local
        && registration.device_id.is_some()
        && registration.device_id == current.registration.device_id;
    let live = is_live(current, now_ms);
    if same || same_device {
        if live && !registrant.fresh {
            return Err(Refusal::NotFresh);
        }
        return Ok(HubRecord {
            registration,
            last_seen_at_ms: now_ms,
            ..current.clone()
        });
    }
    if live {
        return Err(Refusal::Taken);
    }
    Ok(fresh(registration, now_ms))
}

fn fresh(registration: Registration, now_ms: i64) -> HubRecord {
    HubRecord {
        hub_id: Uuid::now_v7(),
        registration,
        created_at_ms: now_ms,
        last_seen_at_ms: now_ms,
    }
}

/// Whether `registration` is well formed: a cloud hub names its machine
/// and domain, a local hub its device; keys and names have their shapes.
///
/// # Errors
/// [`Refusal::Invalid`] naming what is wrong.
pub fn check(registration: &Registration) -> Result<(), Refusal> {
    let short = |value: &Option<String>| value.as_deref().is_none_or(|v| plain(v, 253));
    if !(short(&registration.device_id)
        && short(&registration.machine)
        && short(&registration.region)
        && short(&registration.domain)
        && short(&registration.session_id))
    {
        return Err(Refusal::Invalid("a name is empty, too long or not plain"));
    }
    if let Some(key) = &registration.public_key {
        if key.len() != 64 || !key.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f')) {
            return Err(Refusal::Invalid("public_key is not 64 lowercase hex"));
        }
    }
    match registration.kind {
        HubKind::Cloud if registration.machine.is_none() || registration.domain.is_none() => {
            Err(Refusal::Invalid("a cloud hub names its machine and domain"))
        }
        HubKind::Local if registration.device_id.is_none() => {
            Err(Refusal::Invalid("a local hub names its device"))
        }
        _ => Ok(()),
    }
}

/// Whether `value` is 1 to `max` bytes of letters, digits and `-._:`.
fn plain(value: &str, max: usize) -> bool {
    !value.is_empty()
        && value.len() <= max
        && value
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'.' | b'_' | b':'))
}

/// The hub rows of a signed-in caller's tenant.
#[async_trait]
pub trait Hubs: Send + Sync {
    /// The tenant's hub, retired or not.
    async fn get(&self, tenant: Tenant) -> Result<Option<HubRecord>, DbError>;

    /// Keep `record` as the tenant's hub.
    async fn put(&self, tenant: Tenant, record: &HubRecord) -> Result<(), DbError>;

    /// Forget the tenant's hub.
    async fn delete(&self, tenant: Tenant) -> Result<(), DbError>;
}

/// [`Hubs`] in Postgres, through aura-db's keyed rows.
pub struct PgHubs {
    pool: PgPool,
}

impl PgHubs {
    /// Serve from `pool`.
    #[must_use]
    pub const fn new(pool: PgPool) -> Self {
        Self { pool }
    }

    async fn begin(&self, tenant: Tenant) -> Result<TenantTx, DbError> {
        TenantTx::begin(&self.pool, tenant).await
    }
}

#[async_trait]
impl Hubs for PgHubs {
    async fn get(&self, tenant: Tenant) -> Result<Option<HubRecord>, DbError> {
        let mut tx = self.begin(tenant).await?;
        let rows = aura_db::keyed_rows(&mut tx, HUB_WRITER, HUBS).await?;
        Ok(rows
            .into_iter()
            .find(|row| row.key == tenant.user_id.as_bytes())
            .and_then(|row| parsed(&row.body)))
    }

    async fn put(&self, tenant: Tenant, record: &HubRecord) -> Result<(), DbError> {
        let body = serde_json::to_vec(record).map_err(|e| DbError::Query {
            what: "encode a hub row",
            target: "hubs".to_string(),
            why: e.to_string(),
        })?;
        let digest = Sha256::digest(&body).to_vec();
        let row = KeyedRow {
            key: tenant.user_id.as_bytes().to_vec(),
            digest,
            body,
        };
        let mut tx = self.begin(tenant).await?;
        aura_db::put_keyed(&mut tx, HUB_WRITER, HUBS, &[row]).await?;
        tx.commit().await
    }

    async fn delete(&self, tenant: Tenant) -> Result<(), DbError> {
        let mut tx = self.begin(tenant).await?;
        let keys = [tenant.user_id.as_bytes().to_vec()];
        aura_db::delete_keyed(&mut tx, HUB_WRITER, HUBS, &keys).await?;
        tx.commit().await
    }
}

/// A kept body as a record; one that isn't is left out and logged.
pub(crate) fn parsed(body: &[u8]) -> Option<HubRecord> {
    serde_json::from_slice(body)
        .map_err(|error| tracing::warn!(%error, "a kept hub row doesn't read; left out"))
        .ok()
}

#[cfg(test)]
mod tests;
