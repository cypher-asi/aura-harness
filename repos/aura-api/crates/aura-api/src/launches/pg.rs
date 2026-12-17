//! [`PgLaunches`]: the launch record in Postgres, one tenant transaction
//! per call, through aura-db's `launches` functions.

use super::row::{launch, new_row, word};
use super::LaunchStores;
use async_trait::async_trait;
use aura_db::{LaunchSwap, PgPool, Reservation, Tenant, TenantTx, Uuid};
use aura_launch::record::Launch;
use aura_launch::store::{LaunchStore, Reserved, Slot, StoreError};
use aura_launch::wire::Phase;
use std::sync::Arc;

/// Every tenant's launches in Postgres.
pub struct PgLaunches {
    pool: PgPool,
}

impl PgLaunches {
    #[must_use]
    pub const fn new(pool: PgPool) -> Self {
        Self { pool }
    }
}

impl LaunchStores for PgLaunches {
    fn for_tenant(&self, tenant: Tenant) -> Arc<dyn LaunchStore> {
        Arc::new(PgLaunchStore {
            pool: self.pool.clone(),
            tenant,
        })
    }
}

/// One tenant's launches in Postgres.
pub struct PgLaunchStore {
    pool: PgPool,
    tenant: Tenant,
}

/// The database failed: logged here with its cause, which holds no
/// secret (aura-db's errors never carry the URL's credentials).
fn failed(what: &'static str) -> impl FnOnce(aura_db::DbError) -> StoreError {
    move |error| {
        tracing::warn!(target: "aura_api::launch", what, %error, "launch store");
        StoreError { what }
    }
}

impl PgLaunchStore {
    async fn tx(&self, what: &'static str) -> Result<TenantTx, StoreError> {
        TenantTx::begin(&self.pool, self.tenant)
            .await
            .map_err(failed(what))
    }
}

#[async_trait]
impl LaunchStore for PgLaunchStore {
    async fn find(&self, key: &str, member: &str) -> Result<Option<Launch>, StoreError> {
        let mut tx = self.tx("find a launch").await?;
        let row = aura_db::find_launch(&mut tx, key, member)
            .await
            .map_err(failed("find a launch"))?;
        row.map(launch).transpose()
    }

    async fn reserve(&self, new: &Launch) -> Result<Reserved, StoreError> {
        let row = new_row(new)?;
        let mut tx = self.tx("reserve a launch").await?;
        let reservation = aura_db::reserve_launch(&mut tx, &row)
            .await
            .map_err(failed("reserve a launch"))?;
        tx.commit().await.map_err(failed("reserve a launch"))?;
        Ok(match reservation {
            Reservation::Created(row) => Reserved::Created(launch(row)?),
            Reservation::Existing(row) => Reserved::Existing(launch(row)?),
            Reservation::SlotTaken => Reserved::SlotTaken,
        })
    }

    async fn get(&self, id: Uuid) -> Result<Option<Launch>, StoreError> {
        let mut tx = self.tx("read a launch").await?;
        let row = aura_db::launch(&mut tx, id)
            .await
            .map_err(failed("read a launch"))?;
        row.map(launch).transpose()
    }

    async fn lease(
        &self,
        id: Uuid,
        owner: &str,
        now_ms: i64,
        until_ms: i64,
    ) -> Result<Option<Launch>, StoreError> {
        let mut tx = self.tx("lease a launch").await?;
        let row = aura_db::lease_launch(&mut tx, id, owner, now_ms, until_ms)
            .await
            .map_err(failed("lease a launch"))?;
        tx.commit().await.map_err(failed("lease a launch"))?;
        row.map(launch).transpose()
    }

    async fn swap(
        &self,
        expected: Phase,
        owner: &str,
        now_ms: i64,
        next: &Launch,
    ) -> Result<bool, StoreError> {
        let body = super::row::body(&next.body)?;
        let state = word(&next.state)?;
        let swap = LaunchSwap {
            id: next.id,
            expected_phase: expected.as_str(),
            owner,
            now_ms,
            phase: next.phase.as_str(),
            state: &state,
            instance: next.instance.as_deref(),
            body: &body,
        };
        let mut tx = self.tx("record a phase").await?;
        let swapped = aura_db::swap_launch(&mut tx, &swap)
            .await
            .map_err(failed("record a phase"))?;
        tx.commit().await.map_err(failed("record a phase"))?;
        Ok(swapped)
    }

    async fn release_lease(&self, id: Uuid, owner: &str) -> Result<(), StoreError> {
        let mut tx = self.tx("release a lease").await?;
        aura_db::release_launch_lease(&mut tx, id, owner)
            .await
            .map_err(failed("release a lease"))?;
        tx.commit().await.map_err(failed("release a lease"))
    }

    async fn slots(&self) -> Result<Vec<Slot>, StoreError> {
        let mut tx = self.tx("read reservations").await?;
        let rows = aura_db::vm_slots(&mut tx)
            .await
            .map_err(failed("read reservations"))?;
        let open = aura_db::open_launches(&mut tx)
            .await
            .map_err(failed("read reservations"))?;
        let recorded = aura_db::launch_generations(&mut tx)
            .await
            .map_err(failed("read reservations"))?;
        let mut slots = Vec::with_capacity(rows.len());
        for row in rows {
            let open = open.iter().find(|l| l.generation == row.generation);
            let launch = match open {
                Some(l) => Some((l.id, launch(l.clone())?.state)),
                // A closed launch whose row is not yet released.
                None if recorded.contains(&row.generation) => {
                    Some((Uuid::nil(), aura_launch::wire::LaunchState::Failed))
                }
                None => None,
            };
            slots.push(Slot {
                ordinal: u16::try_from(row.ordinal).map_err(|_| StoreError {
                    what: "read reservations",
                })?,
                machine: row.machine,
                generation: row.generation,
                member: row.binding.map(|(agent, _)| agent),
                launch,
            });
        }
        Ok(slots)
    }

    async fn grants(&self) -> Result<Vec<u16>, StoreError> {
        let mut tx = self.tx("read slot grants").await?;
        let grants = aura_db::vm_grants(&mut tx)
            .await
            .map_err(failed("read slot grants"))?;
        Ok(grants
            .into_iter()
            .filter_map(|g| u16::try_from(g).ok())
            .collect())
    }

    async fn release_reservation(&self, generation: &str) -> Result<(), StoreError> {
        let mut tx = self.tx("release a reservation").await?;
        aura_db::release_vm(&mut tx, generation)
            .await
            .map_err(failed("release a reservation"))?;
        tx.commit().await.map_err(failed("release a reservation"))
    }

    async fn stale(&self, before_ms: i64) -> Result<Vec<Launch>, StoreError> {
        let mut tx = self.tx("read stale launches").await?;
        let rows = aura_db::stale_launches(&mut tx, before_ms)
            .await
            .map_err(failed("read stale launches"))?;
        rows.into_iter().map(launch).collect()
    }
}
