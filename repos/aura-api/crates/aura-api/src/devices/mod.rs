//! [`Devices`]: the device relay, how a phone sees and drives the
//! coordinator a desktop runs.
//!
//! A desktop publishes its state (its channels and their recent chat) as
//! one JSON document under its device id; a phone reads every published
//! state, and leaves commands (send a message, answer an approval) under
//! the desktop's id, which the desktop takes and deletes once applied.
//! aura-api checks a body's size and that it is a JSON object, and reads
//! nothing else in it: the wire types are the harness's `aura-relay`.
//!
//! # Storage
//!
//! Rows of aura-db's `keyed_rows` (no migration of their own), under two
//! table codes listed in [`aura_db::ASSIGNED`], written by aura-api as
//! one writer, [`RELAY_WRITER`]:
//!
//! - [`STATES`]: key = the device id's 16 bytes; body = its state.
//! - [`COMMANDS`]: key = the device id's 16 bytes, then the command id's
//!   16 bytes; body = the command. Read in key order, so commands with
//!   UUIDv7 ids come oldest first.
//!
//! Bodies are stored as sent, under TLS, row-level security and the
//! database's encryption at rest; once the per-org data key exists
//! (repos/aura-harness/docs/postgres-migration.md, section 6) devices
//! seal them, and this module stays as it is.

mod memory;

pub use memory::MemoryDevices;

use crate::schema::Schema;
use async_trait::async_trait;
use aura_db::{DbError, KeyedRow, PgPool, Table, Tenant, TenantTx, Uuid};
use sha2::{Digest, Sha256};
use std::sync::Arc;

/// The table of published device states.
pub const STATES: Table = Table::new(50, "device_states");

/// The table of commands waiting for a device.
pub const COMMANDS: Table = Table::new(51, "device_commands");

/// The `writer_id` of every relay row: aura-api itself, not a data
/// directory.
pub const RELAY_WRITER: Uuid = Uuid::from_u128(0x6175_7261_2d61_7069_2d72_656c_6179_0001);

/// Largest state a device may publish.
pub const MAX_STATE_BYTES: usize = 512 * 1024;

/// Largest command.
pub const MAX_COMMAND_BYTES: usize = 16 * 1024;

/// Most commands that may wait for one device; a device that stopped
/// taking them doesn't grow its queue without end.
pub const MAX_PENDING_COMMANDS: usize = 64;

/// The relay's rows of a signed-in caller's tenant.
#[async_trait]
pub trait Devices: Send + Sync {
    /// Every published state, by device id.
    async fn states(&self, tenant: Tenant) -> Result<Vec<(Uuid, Vec<u8>)>, DbError>;

    /// Whether `device` has a published state.
    async fn known(&self, tenant: Tenant, device: Uuid) -> Result<bool, DbError>;

    /// Publish `device`'s state, replacing the last one.
    async fn publish(&self, tenant: Tenant, device: Uuid, body: Vec<u8>) -> Result<(), DbError>;

    /// Forget `device`: its state and the commands waiting for it.
    async fn forget(&self, tenant: Tenant, device: Uuid) -> Result<(), DbError>;

    /// The commands waiting for `device`, by command id.
    async fn commands(&self, tenant: Tenant, device: Uuid)
        -> Result<Vec<(Uuid, Vec<u8>)>, DbError>;

    /// Leave `command` for `device`; putting the same id again replaces it.
    async fn put_command(
        &self,
        tenant: Tenant,
        device: Uuid,
        command: Uuid,
        body: Vec<u8>,
    ) -> Result<(), DbError>;

    /// Delete `command` once `device` has applied it; deleting one that
    /// is gone is not an error.
    async fn take_command(
        &self,
        tenant: Tenant,
        device: Uuid,
        command: Uuid,
    ) -> Result<(), DbError>;
}

/// The key of `command` for `device` in [`COMMANDS`].
#[must_use]
pub fn command_key(device: Uuid, command: Uuid) -> Vec<u8> {
    let mut key = Vec::with_capacity(32);
    key.extend_from_slice(device.as_bytes());
    key.extend_from_slice(command.as_bytes());
    key
}

/// The command id of a [`COMMANDS`] key of `device`, or `None` for
/// another device's key.
#[must_use]
pub fn command_of(device: Uuid, key: &[u8]) -> Option<Uuid> {
    let rest = key.strip_prefix(device.as_bytes().as_slice())?;
    Uuid::from_slice(rest).ok()
}

/// `body` as a keyed row under `key`, its digest the body's SHA-256.
fn row(key: Vec<u8>, body: Vec<u8>) -> KeyedRow {
    let digest = Sha256::digest(&body).to_vec();
    KeyedRow { key, digest, body }
}

/// [`Devices`] in Postgres, through aura-db's keyed rows.
pub struct PgDevices {
    pool: PgPool,
    schema: Arc<Schema>,
}

impl PgDevices {
    /// Serve from `pool`, with `schema` its schema.
    #[must_use]
    pub const fn new(pool: PgPool, schema: Arc<Schema>) -> Self {
        Self { pool, schema }
    }

    async fn begin(&self, tenant: Tenant) -> Result<TenantTx, DbError> {
        self.schema.ensure().await?;
        TenantTx::begin(&self.pool, tenant).await
    }
}

#[async_trait]
impl Devices for PgDevices {
    async fn states(&self, tenant: Tenant) -> Result<Vec<(Uuid, Vec<u8>)>, DbError> {
        let mut tx = self.begin(tenant).await?;
        let rows = aura_db::keyed_rows(&mut tx, RELAY_WRITER, STATES).await?;
        Ok(rows
            .into_iter()
            .filter_map(|row| Some((Uuid::from_slice(&row.key).ok()?, row.body)))
            .collect())
    }

    async fn known(&self, tenant: Tenant, device: Uuid) -> Result<bool, DbError> {
        let mut tx = self.begin(tenant).await?;
        let keys = aura_db::keyed_digests(&mut tx, RELAY_WRITER, STATES).await?;
        Ok(keys.iter().any(|(key, _)| key == device.as_bytes()))
    }

    async fn publish(&self, tenant: Tenant, device: Uuid, body: Vec<u8>) -> Result<(), DbError> {
        let mut tx = self.begin(tenant).await?;
        let rows = [row(device.as_bytes().to_vec(), body)];
        aura_db::put_keyed(&mut tx, RELAY_WRITER, STATES, &rows).await?;
        tx.commit().await
    }

    async fn forget(&self, tenant: Tenant, device: Uuid) -> Result<(), DbError> {
        let mut tx = self.begin(tenant).await?;
        let waiting: Vec<Vec<u8>> = aura_db::keyed_digests(&mut tx, RELAY_WRITER, COMMANDS)
            .await?
            .into_iter()
            .map(|(key, _)| key)
            .filter(|key| command_of(device, key).is_some())
            .collect();
        aura_db::delete_keyed(&mut tx, RELAY_WRITER, COMMANDS, &waiting).await?;
        let state = [device.as_bytes().to_vec()];
        aura_db::delete_keyed(&mut tx, RELAY_WRITER, STATES, &state).await?;
        tx.commit().await
    }

    async fn commands(
        &self,
        tenant: Tenant,
        device: Uuid,
    ) -> Result<Vec<(Uuid, Vec<u8>)>, DbError> {
        let mut tx = self.begin(tenant).await?;
        let rows = aura_db::keyed_rows(&mut tx, RELAY_WRITER, COMMANDS).await?;
        Ok(rows
            .into_iter()
            .filter_map(|row| Some((command_of(device, &row.key)?, row.body)))
            .collect())
    }

    async fn put_command(
        &self,
        tenant: Tenant,
        device: Uuid,
        command: Uuid,
        body: Vec<u8>,
    ) -> Result<(), DbError> {
        let mut tx = self.begin(tenant).await?;
        let rows = [row(command_key(device, command), body)];
        aura_db::put_keyed(&mut tx, RELAY_WRITER, COMMANDS, &rows).await?;
        tx.commit().await
    }

    async fn take_command(
        &self,
        tenant: Tenant,
        device: Uuid,
        command: Uuid,
    ) -> Result<(), DbError> {
        let mut tx = self.begin(tenant).await?;
        let keys = [command_key(device, command)];
        aura_db::delete_keyed(&mut tx, RELAY_WRITER, COMMANDS, &keys).await?;
        tx.commit().await
    }
}

#[cfg(test)]
mod tests;
