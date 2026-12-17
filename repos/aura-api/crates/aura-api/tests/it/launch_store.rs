//! aura-api's launch stores keep `aura-launch`'s store contract: the
//! in-memory one over `MemoryMakings` always, the Postgres one when
//! `AURA_DB_TEST_URL` names a database.

use async_trait::async_trait;
use aura_api::cloud_hubs::{Makings, MemoryMakings};
use aura_api::launches::{LaunchStores, MakingsLaunches, PgLaunches};
use aura_db::{PgPool, Tenant, TenantTx, VmSlot};
use aura_launch::fake::contract::{check_store, Seed};
use std::sync::{Arc, Mutex};

/// Grants and legacy rows written through `Makings`, as the old path does.
struct MakingsSeed {
    makings: Arc<MemoryMakings>,
    tenant: Tenant,
    grants: Mutex<Vec<i16>>,
}

#[async_trait]
impl Seed for MakingsSeed {
    async fn grant(&self, ordinal: u16) {
        let mut grants = self.grants.lock().unwrap();
        grants.push(i16::try_from(ordinal).unwrap());
        self.makings.grant_slots(self.tenant, grants.clone());
    }

    async fn add_legacy(
        &self,
        ordinal: u16,
        machine: &str,
        generation: &str,
        member: Option<&str>,
    ) {
        if ordinal > 0 {
            self.grant(ordinal).await;
        }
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
    let seed = MakingsSeed {
        makings,
        tenant,
        grants: Mutex::default(),
    };
    check_store(
        &*launches.for_tenant(tenant),
        &seed,
        "aura-vm-0123456789abcdef0123456789abcdef",
    )
    .await;
}

/// Grants as an operator writes them (a policy only for this), legacy
/// rows through aura-db's old reservation.
struct PgSeed {
    pool: PgPool,
    tenant: Tenant,
}

#[async_trait]
impl Seed for PgSeed {
    async fn grant(&self, ordinal: u16) {
        let mut tx = TenantTx::begin(&self.pool, self.tenant).await.unwrap();
        for sql in ["CREATE POLICY fixture_grant ON vm_slot_grants FOR INSERT WITH CHECK (true)"] {
            sqlx::query(sql).execute(tx.raw()).await.unwrap();
        }
        sqlx::query("INSERT INTO vm_slot_grants (org_id,user_id,ordinal) VALUES ($1,$2,$3)")
            .bind(self.tenant.org_id)
            .bind(self.tenant.user_id)
            .bind(i16::try_from(ordinal).unwrap())
            .execute(tx.raw())
            .await
            .unwrap();
        sqlx::query("DROP POLICY fixture_grant ON vm_slot_grants")
            .execute(tx.raw())
            .await
            .unwrap();
        tx.commit().await.unwrap();
    }

    async fn add_legacy(
        &self,
        ordinal: u16,
        machine: &str,
        generation: &str,
        member: Option<&str>,
    ) {
        if ordinal > 0 {
            self.grant(ordinal).await;
        }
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
