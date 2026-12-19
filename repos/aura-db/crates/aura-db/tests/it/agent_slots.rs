use crate::support::TestDb;
use aura_db::{agent_slots, ensure_personal_org, AgentSlot, PgPool, Tenant, TenantTx};

async fn channel(db: &TestDb, tenant: Tenant, enabled: bool) -> String {
    let mut tx = TenantTx::begin(&db.admin, tenant).await.unwrap();
    sqlx::query("CREATE POLICY fixture_seed ON fleet_channels FOR INSERT WITH CHECK (true)")
        .execute(tx.raw())
        .await
        .unwrap();
    let pin = sqlx::query_scalar(
        "INSERT INTO fleet_channels (org_id,user_id,holder,instance_id,enabled)
         VALUES ($1,$2,'provider','private:1',$3) RETURNING pin",
    )
    .bind(tenant.org_id)
    .bind(tenant.user_id)
    .bind(enabled)
    .fetch_one(tx.raw())
    .await
    .unwrap();
    sqlx::query("DROP POLICY fixture_seed ON fleet_channels")
        .execute(tx.raw())
        .await
        .unwrap();
    tx.commit().await.unwrap();
    pin
}

#[tokio::test]
async fn installed_versions_are_permanent_and_tenant_scoped() {
    use aura_db::FleetChannel;
    let Some(db) = TestDb::open().await else {
        return;
    };
    let one = ensure_personal_org(&db.app, "one").await.unwrap();
    let other = ensure_personal_org(&db.app, "other").await.unwrap();
    let pin = channel(&db, one, true).await;
    let off = channel(&db, one, false).await;
    let machine = "aura-queue-aabbccdd-01234567";
    let build = "a".repeat(16);
    let sha = "b".repeat(64);
    let mut tx = TenantTx::begin(&db.app, one).await.unwrap();
    let active = FleetChannel::find(&mut tx, &pin).await.unwrap().unwrap();
    let disabled = FleetChannel::find(&mut tx, &off).await.unwrap().unwrap();
    assert!(!disabled
        .record(&mut tx, machine, &build, &sha)
        .await
        .unwrap());
    assert!(active.record(&mut tx, machine, &build, &sha).await.unwrap());
    drop(tx);
    let mut tx = TenantTx::begin(&db.app, one).await.unwrap();
    assert!(active.record(&mut tx, machine, &build, &sha).await.unwrap());
    assert!(!active
        .record(&mut tx, machine, &build, &"e".repeat(64))
        .await
        .unwrap());
    let stored = FleetChannel::find(&mut tx, &pin).await.unwrap().unwrap();
    assert_eq!(stored.versions[machine], (build.clone(), sha.clone()));
    tx.commit().await.unwrap();
    let mut tx = TenantTx::begin(&db.app, other).await.unwrap();
    assert!(FleetChannel::find(&mut tx, &pin).await.unwrap().is_none());
    assert!(!active.record(&mut tx, machine, &build, &sha).await.unwrap());
    for table in ["fleet_channels", "fleet_versions"] {
        let count: i64 = sqlx::query_scalar(&format!("SELECT count(*) FROM {table}"))
            .fetch_one(tx.raw())
            .await
            .unwrap();
        assert_eq!(count, 0);
    }
    tx.commit().await.unwrap();
    db.close().await;
}

async fn approve(db: &TestDb, tenant: Tenant, sha: &str) {
    let mut tx = TenantTx::begin(&db.admin, tenant).await.unwrap();
    sqlx::query("CREATE POLICY fixture_seed ON agent_grants FOR INSERT WITH CHECK (true)")
        .execute(tx.raw())
        .await
        .unwrap();
    sqlx::query(
        "INSERT INTO agent_grants (org_id,user_id,install,release_sha,enabled)
        VALUES ($1,$2,'0123456789ab',$3,true), ($1,$2,'0123456789ab',repeat('e',64),false)",
    )
    .bind(tenant.org_id)
    .bind(tenant.user_id)
    .bind(sha)
    .execute(tx.raw())
    .await
    .unwrap();
    sqlx::query("DROP POLICY fixture_seed ON agent_grants")
        .execute(tx.raw())
        .await
        .unwrap();
    tx.commit().await.unwrap();
}

#[tokio::test]
async fn old_agent_grants_do_not_select_runner_releases() {
    let Some(db) = TestDb::open().await else {
        return;
    };
    let one = ensure_personal_org(&db.app, "one").await.unwrap();
    let other = ensure_personal_org(&db.app, "other").await.unwrap();
    let sha = "a".repeat(64);
    approve(&db, one, &sha).await;
    approve(&db, one, &sha).await;
    for tenant in [one, other] {
        let mut tx = TenantTx::begin(&db.app, tenant).await.unwrap();
        assert!(aura_db::fleet_pin(&mut tx, None).await.unwrap().is_none());
        tx.commit().await.unwrap();
    }
    approve(&db, one, &"b".repeat(64)).await;
    let mut tx = TenantTx::begin(&db.app, one).await.unwrap();
    assert!(aura_db::fleet_pin(&mut tx, None).await.unwrap().is_none());
    tx.commit().await.unwrap();
    db.close().await;
}

async fn claim(pool: &PgPool, tenant: Tenant, slot: &AgentSlot, digit: &str) -> bool {
    let mut tx = TenantTx::begin(pool, tenant).await.unwrap();
    let name = format!("aura-agent-0123456789ab-{}", digit.repeat(32));
    let won = slot.bind(&mut tx, &digit.repeat(64), &name).await.unwrap();
    tx.commit().await.unwrap();
    won
}

#[tokio::test]
async fn only_one_agent_can_consume_the_enabled_grant() {
    let Some(db) = TestDb::open().await else {
        return;
    };
    let one = ensure_personal_org(&db.app, "one").await.unwrap();
    let other = ensure_personal_org(&db.app, "other").await.unwrap();
    let sha = "a".repeat(64);
    approve(&db, one, &sha).await;
    let mut tx = TenantTx::begin(&db.app, one).await.unwrap();
    assert!(agent_slots(&mut tx, &"b".repeat(64))
        .await
        .unwrap()
        .is_empty());
    let mut slots = agent_slots(&mut tx, &sha).await.unwrap();
    assert_eq!(slots.len(), 1);
    let slot = slots.pop().unwrap();
    tx.commit().await.unwrap();
    assert!(!claim(&db.app, other, &slot, "a").await);
    let (a, b) = tokio::join!(
        claim(&db.app, one, &slot, "a"),
        claim(&db.app, one, &slot, "b")
    );
    assert_ne!(a, b);
    assert_invisible(&db.app, other).await;
    let mut tx = TenantTx::begin(&db.app, one).await.unwrap();
    let bindings = aura_db::agent_bindings(&mut tx).await.unwrap();
    assert_eq!(bindings.len(), 1);
    assert_eq!(bindings[0].digest, sha);
    for sql in [
        "DELETE FROM agent_bindings",
        "UPDATE agent_grants SET enabled=true",
    ] {
        assert_eq!(
            sqlx::query(sql)
                .execute(tx.raw())
                .await
                .unwrap()
                .rows_affected(),
            0
        );
    }
    tx.commit().await.unwrap();
    db.close().await;
}

async fn assert_invisible(pool: &PgPool, other: Tenant) {
    let mut tx = TenantTx::begin(pool, other).await.unwrap();
    assert!(aura_db::agent_bindings(&mut tx).await.unwrap().is_empty());
    for table in ["agent_grants", "agent_bindings"] {
        let count: i64 = sqlx::query_scalar(&format!("SELECT count(*) FROM {table}"))
            .fetch_one(tx.raw())
            .await
            .unwrap();
        assert_eq!(count, 0);
    }
    tx.commit().await.unwrap();
}

#[tokio::test]
async fn recovery_is_once_per_reserved_generation() {
    use aura_db::{attach_recovery, read_recovery, release_vm, reserve_vm};
    let Some(db) = TestDb::open().await else {
        return;
    };
    let owner = ensure_personal_org(&db.app, "one").await.unwrap();
    let other = ensure_personal_org(&db.app, "other").await.unwrap();
    let old = "a".repeat(64);
    let new = "b".repeat(64);
    let mut tx = TenantTx::begin(&db.app, owner).await.unwrap();
    assert!(reserve_vm(&mut tx, "node", &old).await.unwrap());
    assert!(!attach_recovery(&mut tx, "node", &new, "bad").await.unwrap());
    assert!(attach_recovery(&mut tx, "node", &old, "receipt")
        .await
        .unwrap());
    assert!(!attach_recovery(&mut tx, "node", &old, "replace")
        .await
        .unwrap());
    tx.commit().await.unwrap();
    let mut tx = TenantTx::begin(&db.app, other).await.unwrap();
    assert_eq!(read_recovery(&mut tx, "node", &old).await.unwrap(), None);
    tx.commit().await.unwrap();
    let mut tx = TenantTx::begin(&db.app, owner).await.unwrap();
    assert_eq!(
        read_recovery(&mut tx, "node", &old)
            .await
            .unwrap()
            .as_deref(),
        Some("receipt")
    );
    release_vm(&mut tx, &old).await.unwrap();
    assert!(reserve_vm(&mut tx, "node", &new).await.unwrap());
    assert_eq!(read_recovery(&mut tx, "node", &old).await.unwrap(), None);
    assert_eq!(read_recovery(&mut tx, "node", &new).await.unwrap(), None);
    assert!(!attach_recovery(&mut tx, "node", &old, "late")
        .await
        .unwrap());
    tx.commit().await.unwrap();
    db.close().await;
}

async fn claim_vm(pool: &PgPool, owner: Tenant, ordinal: i16, member: &str, id: &str) -> bool {
    let mut tx = TenantTx::begin(pool, owner).await.unwrap();
    let slot = aura_db::VmSlot {
        machine: format!("vm-{id}"),
        generation: id.repeat(64),
        ordinal,
        binding: Some((member.repeat(64), "desktop".into())),
    };
    let won = aura_db::reserve_member(&mut tx, &slot).await.unwrap();
    tx.commit().await.unwrap();
    won
}

/// A user takes any free ordinal, with no grant and no ceiling at 63
/// (migration 0013); one reservation per ordinal and per member.
#[tokio::test]
async fn concurrent_vm_slots_need_no_grants_and_keep_members_unique() {
    let Some(db) = TestDb::open().await else {
        return;
    };
    let owner = ensure_personal_org(&db.app, "one").await.unwrap();
    let other = ensure_personal_org(&db.app, "other").await.unwrap();
    assert!(claim_vm(&db.app, owner, 0, "a", "1").await);
    assert!(!claim_vm(&db.app, owner, 1, "a", "2").await, "a has one");
    let (a, b) = tokio::join!(
        claim_vm(&db.app, owner, 1, "b", "2"),
        claim_vm(&db.app, owner, 1, "c", "3")
    );
    assert_ne!(a, b);
    assert!(claim_vm(&db.app, owner, 64, "d", "6").await, "past 63");
    negative_ordinal_is_refused(&db.app, owner).await;
    let mut tx = TenantTx::begin(&db.app, owner).await.unwrap();
    assert!(aura_db::vm_grants(&mut tx).await.unwrap().is_empty());
    let rows = aura_db::vm_slots(&mut tx).await.unwrap();
    assert_eq!(rows.len(), 3);
    assert_eq!(rows[0].machine, "vm-1");
    assert_eq!(rows[2].ordinal, 64);
    aura_db::release_vm(&mut tx, &rows[1].generation)
        .await
        .unwrap();
    tx.commit().await.unwrap();
    let (a, b) = tokio::join!(
        claim_vm(&db.app, owner, 1, "e", "4"),
        claim_vm(&db.app, owner, 2, "e", "5")
    );
    assert_ne!(a, b);
    let mut tx = TenantTx::begin(&db.app, other).await.unwrap();
    assert!(aura_db::vm_slots(&mut tx).await.unwrap().is_empty());
    tx.commit().await.unwrap();
    db.close().await;
}

async fn negative_ordinal_is_refused(pool: &PgPool, owner: Tenant) {
    let mut tx = TenantTx::begin(pool, owner).await.unwrap();
    let slot = aura_db::VmSlot {
        machine: "vm-7".into(),
        generation: "7".repeat(64),
        ordinal: -1,
        binding: Some(("f".repeat(64), "desktop".into())),
    };
    assert!(aura_db::reserve_member(&mut tx, &slot).await.is_err());
}
