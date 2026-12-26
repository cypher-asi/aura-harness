//! A real migrated scratch schema, fake GitHub and Boxd, unchanged app config.
use super::*;
use crate::cloud_hub::SHA;
use crate::schema::Scratch;
use aura_db::{PgPool, TenantTx};

pub(super) async fn approve_two(pool: &PgPool, pin: &str) {
    approve_snapshots(pool, pin, "clean").await;
}

async fn approve_snapshots(pool: &PgPool, pin: &str, snapshot: &str) {
    let tenant = aura_db::ensure_personal_org(pool, USER).await.unwrap();
    let mut tx = TenantTx::begin(pool, tenant).await.unwrap();
    // The test schema owner may not bypass RLS. Allow seeding only in this
    // transaction, in the fresh private test schema.
    sqlx::query("CREATE POLICY fixture_seed ON runner_grants FOR INSERT WITH CHECK (true)")
        .execute(tx.raw())
        .await
        .unwrap();
    sqlx::query(
        "INSERT INTO runner_grants
         (nonce,org_id,user_id,github_id,owner_login,target,release_sha,snapshot,enabled)
         SELECT n,$1,$2,7,'acme','main',$3,$4,true
         FROM (VALUES ('c0ffee00'), ('c0ffee01')) AS grants(n)",
    )
    .bind(tenant.org_id)
    .bind(tenant.user_id)
    .bind(pin)
    .bind(snapshot)
    .execute(tx.raw())
    .await
    .unwrap();
    sqlx::query("DROP POLICY fixture_seed ON runner_grants")
        .execute(tx.raw())
        .await
        .unwrap();
    tx.commit().await.unwrap();
}

#[tokio::test]
async fn two_repositories_share_one_approval_without_redeploying() {
    let Some(scratch) = Scratch::open().await else {
        return;
    };
    let pool = aura_db::connect(&scratch.config).await.unwrap();
    aura_db::migrate(&pool).await.unwrap();
    let blob = FakeBlob::start(Mode::Works).await;
    let store = blob.store(Duration::from_secs(2));
    register(&store).await;
    let (world, boxd) = with_store(false, false, Some(pool.clone()), Some(store)).await;
    world.linked(ALL, "read").await;
    let list = json!({"action":"list","name":""});
    assert_empty_inventory(&world).await;
    approve_two(&pool, SHA).await;
    assert_eq!(world.post_json(FLEET, &list).await.status, StatusCode::OK);
    // A read-only user cannot consume the first grant.
    assert_eq!(
        world.post_json(MANAGED, &prepare()).await.status,
        StatusCode::FORBIDDEN
    );
    world.fake.set_role("acme/app", "octo", 7, "write");
    exercise_runner(&world, &boxd, list).await;
    blob.kept.lock().unwrap().objects.clear();
    assert_empty_inventory(&world).await;
    assert_eq!(
        world.post_json(MANAGED, &prepare()).await.status,
        StatusCode::FORBIDDEN
    );
    pool.close().await;
    scratch.close().await;
}

async fn exercise_runner(world: &World, boxd: &FakeBoxd, list: Value) {
    check_scope(world, boxd).await;
    // An unbound grant cannot adopt a VM that already occupies its name.
    boxd.state()
        .machines
        .insert(name(), FakeBoxd::holder(&name()));
    let refused = world.post_json(MANAGED, &prepare()).await;
    assert_eq!(refused.status, StatusCode::FORBIDDEN);
    assert_eq!(refused.json(), refusal("instance"));
    boxd.state().machines.remove(&name());
    guest(boxd, &name(), "fake:2", &prepare());
    for _ in 0..2 {
        let answer = world.post_json(MANAGED, &prepare()).await;
        assert_eq!(answer.status, StatusCode::OK, "{}", answer.text);
        assert_eq!(answer.json()["name"], name());
    }
    add_second_and_check_limit(world, boxd).await;
    assert_eq!(
        world.post_json(FLEET, &list).await.json()["machines"]
            .as_array()
            .unwrap()
            .len(),
        2
    );
    boxd.state().machines.remove(&name());
    let refused = world.post_json(MANAGED, &prepare()).await;
    assert_eq!(refused.status, StatusCode::FORBIDDEN);
    assert_eq!(refused.json(), refusal("partial_allocation"));
    assert_eq!(
        boxd.calls()
            .iter()
            .filter(|c| c.starts_with("CreateVm"))
            .count(),
        2
    );
}

async fn check_scope(world: &World, boxd: &FakeBoxd) {
    let before = boxd.calls();
    for (field, value) in [
        ("repository", "another/app"),
        ("target", "release"),
        ("action", "probe"),
    ] {
        let mut request = prepare();
        request[field] = json!(value);
        assert_eq!(
            world.post_json(MANAGED, &request).await.status,
            StatusCode::FORBIDDEN
        );
    }
    assert_eq!(boxd.calls(), before);
}

async fn add_second_and_check_limit(world: &World, boxd: &FakeBoxd) {
    for (id, repo) in [(12, "acme/second"), (13, "acme/third")] {
        world
            .fake
            .install(5, "acme", ALL, &[(11, "acme/app"), (id, repo)]);
        world.fake.set_role(repo, "octo", 7, "write");
        let mut request = prepare();
        request["repository"] = json!(repo);
        request["repository_id"] = json!(id);
        let slot = slot_name(repo, "c0ffee01");
        guest(boxd, &slot, "fake:3", &request);
        let answer = world.post_json(MANAGED, &request).await;
        if id == 12 {
            assert_eq!(answer.status, StatusCode::OK, "{}", answer.text);
            assert_eq!(answer.json()["name"], slot);
        } else {
            assert_eq!(answer.status, StatusCode::FORBIDDEN);
        }
    }
}

#[tokio::test]
async fn approved_capture_without_private_receipt() {
    let Some(scratch) = Scratch::open().await else {
        return;
    };
    let pool = aura_db::connect(&scratch.config).await.unwrap();
    aura_db::migrate(&pool).await.unwrap();
    let blob = FakeBlob::start(Mode::Works).await;
    let store = blob.store(Duration::from_secs(2));
    let (world, boxd) = with_store(false, false, Some(pool.clone()), Some(store)).await;
    world.linked(ALL, "write").await;
    published::publish_main(&blob, &boxd);
    approve_snapshots(&pool, SHA, &published::capture(1).id).await;
    guest(&boxd, &name(), "fake:2", &prepare());
    for _ in 0..2 {
        let answer = world.post_json(MANAGED, &prepare()).await;
        assert_eq!(answer.status, StatusCode::OK, "{}", answer.text);
    }
    assert_eq!(
        boxd.calls()
            .iter()
            .filter(|c| c.starts_with("CreateVm"))
            .count(),
        1
    );
    pool.close().await;
    scratch.close().await;
}

#[tokio::test]
async fn no_grant_requires_live_access_and_pins_the_promoted_image() {
    let Some(scratch) = Scratch::open().await else {
        return;
    };
    let pool = aura_db::connect(&scratch.config).await.unwrap();
    aura_db::migrate(&pool).await.unwrap();
    let blob = FakeBlob::start(Mode::Works).await;
    let store = blob.store(Duration::from_secs(2));
    let (world, boxd) = with_store(false, false, Some(pool.clone()), Some(store)).await;
    world.linked(ALL, "read").await;
    let tenant = aura_db::ensure_personal_org(&pool, USER).await.unwrap();
    published::publish_main(&blob, &boxd);
    assert_eq!(
        world.post_json(MANAGED, &prepare()).await.json(),
        refusal("github_access")
    );
    let mut tx = TenantTx::begin(&pool, tenant).await.unwrap();
    assert!(aura_db::RunnerSlot::assignments(&mut tx, 7)
        .await
        .unwrap()
        .is_empty());
    tx.commit().await.unwrap();
    world.fake.set_role("acme/app", "octo", 7, "write");
    blob.kept
        .lock()
        .unwrap()
        .objects
        .remove("/cloud-images/v2/main.json");
    assert_eq!(
        world.post_json(MANAGED, &prepare()).await.status,
        StatusCode::FORBIDDEN
    );
    published::publish_main(&blob, &boxd);
    check_automatic(&world, &boxd, &blob, tenant).await;
    pool.close().await;
    scratch.close().await;
}

async fn check_renewal(world: &World, boxd: &FakeBoxd, slot: &str) {
    let receipt = {
        let mut state = boxd.state();
        let mut reply: Value = serde_json::from_str(state.queue_reply.as_ref().unwrap()).unwrap();
        reply["lease"] =
            json!({"owner":format!("runner:{slot}"),"epoch":1,"expires_at":"2099-01-01T00:00:00Z"});
        state.queue_reply = Some(reply.to_string());
        let (_, bytes) = state
            .stdins
            .iter()
            .find(|(cmd, _)| cmd.contains("cat > /var/lib/aura/runner.receipt"))
            .unwrap();
        String::from_utf8(bytes.clone()).unwrap()
    };
    for (role, status) in [("write", StatusCode::OK), ("read", StatusCode::FORBIDDEN)] {
        world.fake.set_role("acme/app", "octo", 7, role);
        let answer = world
            .send(
                "POST",
                "/v1/cloud/fleet/runner/renew",
                false,
                Some(("text/plain", receipt.clone())),
            )
            .await;
        assert_eq!(answer.status, status, "{}", answer.text);
    }
}

async fn check_automatic(world: &World, boxd: &FakeBoxd, blob: &FakeBlob, tenant: aura_db::Tenant) {
    let key = format!("runner:{}:{}:11:main", tenant.org_id, tenant.user_id);
    let slot = slot_name("acme/app", &blake3::hash(key.as_bytes()).to_hex()[..8]);
    guest(boxd, &slot, "fake:2", &prepare());
    for _ in 0..2 {
        let answer = world.post_json(MANAGED, &prepare()).await;
        assert_eq!(answer.status, StatusCode::OK, "{}", answer.text);
        assert_eq!(answer.json()["name"], slot);
        published::publish(blob, boxd, 2, &"d".repeat(64), &"e".repeat(16));
    }
    assert_eq!(
        boxd.calls()
            .iter()
            .filter(|c| c.starts_with("CreateVm"))
            .count(),
        1
    );
    let list = json!({"action":"list","name":""});
    assert_eq!(
        world.post_json(FLEET, &list).await.json()["machines"]
            .as_array()
            .unwrap()
            .len(),
        1
    );
    check_renewal(world, boxd, &slot).await;
}
