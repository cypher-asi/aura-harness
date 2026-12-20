//! aura-api's launch stores keep `aura-launch`'s store contract: the
//! in-memory one over `MemoryMakings` always, the Postgres one when
//! `AURA_DB_TEST_URL` names a database.

use async_trait::async_trait;
use aura_api::cloud_hubs::{Makings, MemoryMakings};
use aura_api::launches::{LaunchStores, MakingsLaunches, PgLaunches};
use aura_db::{PgPool, Tenant, TenantTx, VmSlot};
use aura_launch::fake::contract::{check_store, Seed};
use std::sync::Arc;

/// Legacy rows written through `Makings`, as the old path does.
struct MakingsSeed {
    makings: Arc<MemoryMakings>,
    tenant: Tenant,
}

#[async_trait]
impl Seed for MakingsSeed {
    async fn add_legacy(
        &self,
        ordinal: u16,
        machine: &str,
        generation: &str,
        member: Option<&str>,
    ) {
        let slot = VmSlot {
            ordinal: i16::try_from(ordinal).unwrap(),
            machine: machine.into(),
            generation: generation.into(),
            binding: member.map(|m| (m.to_owned(), "legacy".to_owned())),
        };
        assert!(self
            .makings
            .reserve_member(self.tenant, &slot)
            .await
            .unwrap());
    }
}

#[tokio::test]
async fn the_memory_store_keeps_the_launch_store_contract() {
    let makings = Arc::new(MemoryMakings::default());
    let tenant = Tenant {
        org_id: aura_db::Uuid::now_v7(),
        user_id: aura_db::Uuid::now_v7(),
    };
    let launches = MakingsLaunches::new(Arc::clone(&makings) as Arc<dyn Makings>);
    let seed = MakingsSeed { makings, tenant };
    check_store(
        &*launches.for_tenant(tenant),
        &seed,
        "aura-vm-0123456789abcdef0123456789abcdef",
    )
    .await;
}

/// Legacy rows through aura-db's reservation, as the old path writes them.
struct PgSeed {
    pool: PgPool,
    tenant: Tenant,
}

#[async_trait]
impl Seed for PgSeed {
    async fn add_legacy(
        &self,
        ordinal: u16,
        machine: &str,
        generation: &str,
        member: Option<&str>,
    ) {
        let slot = VmSlot {
            ordinal: i16::try_from(ordinal).unwrap(),
            machine: machine.into(),
            generation: generation.into(),
            binding: member.map(|m| (m.to_owned(), "legacy".to_owned())),
        };
        let mut tx = TenantTx::begin(&self.pool, self.tenant).await.unwrap();
        assert!(aura_db::reserve_member(&mut tx, &slot).await.unwrap());
        tx.commit().await.unwrap();
    }
}

#[tokio::test]
async fn the_postgres_store_keeps_the_launch_store_contract() {
    let Some(scratch) = crate::schema::Scratch::open().await else {
        return;
    };
    let pool = aura_db::connect(&scratch.config).await.unwrap();
    aura_db::migrate(&pool).await.unwrap();
    let tenant = aura_db::ensure_personal_org(&pool, "launch-contract")
        .await
        .unwrap();
    let launches = PgLaunches::new(pool.clone());
    let seed = PgSeed {
        pool: pool.clone(),
        tenant,
    };
    check_store(
        &*launches.for_tenant(tenant),
        &seed,
        "aura-vm-fedcba9876543210fedcba9876543210",
    )
    .await;
    pool.close().await;
    scratch.close().await;
}
