//! One running API, no GitHub link, no runner grants and no static roster.
use super::*;
use crate::{cloud_hub::SHA, schema::Scratch};

const INSTALL: &str = "0123456789ab";

async fn approve(db: &aura_db::PgPool) {
    grant(db, SHA).await;
}

pub(super) async fn grant(db: &aura_db::PgPool, pin: &str) {
    let tenant = aura_db::ensure_personal_org(db, USER).await.unwrap();
    let mut tx = aura_db::TenantTx::begin(db, tenant).await.unwrap();
    sqlx::query("CREATE POLICY fixture_seed ON agent_grants FOR INSERT WITH CHECK (true)")
        .execute(tx.raw())
        .await
        .unwrap();
    sqlx::query(
        "INSERT INTO agent_grants (org_id,user_id,install,release_sha,enabled)
        VALUES ($1,$2,$3,$4,true)",
    )
    .bind(tenant.org_id)
    .bind(tenant.user_id)
    .bind(INSTALL)
    .bind(pin)
    .execute(tx.raw())
    .await
    .unwrap();
    sqlx::query("DROP POLICY fixture_seed ON agent_grants")
        .execute(tx.raw())
        .await
        .unwrap();
    tx.commit().await.unwrap();
}

pub(super) fn request(agent: &str) -> Value {
    let hash = blake3::hash(agent.as_bytes()).to_hex();
    let name = format!("aura-agent-{INSTALL}-{}", &hash[..32]);
    let owner = blake3::hash(format!("aura-owner:zid:{USER}").as_bytes()).to_hex();
    json!({"action":"bootstrap","name":name,"agent":agent,"owner":&owner[..8]})
}

#[tokio::test]
async fn fresh_agent_can_list_bootstrap_and_clean_up_without_a_runner() {
    launch(false).await;
    launch(true).await;
}

async fn launch(static_release: bool) {
    let Some(scratch) = Scratch::open().await else {
        return;
    };
    let pool = aura_db::connect(&scratch.config).await.unwrap();
    aura_db::migrate(&pool).await.unwrap();
    let blob = FakeBlob::start(Mode::Works).await;
    let store = blob.store(Duration::from_secs(2));
    let (world, boxd) = with_store(
        false,
        static_release,
        Some(pool.clone()),
        Some(store.clone()),
    )
    .await;
    let list = json!({"action":"list","name":""});
    assert_eq!(
        world.post_json(FLEET, &list).await.status,
        StatusCode::FORBIDDEN
    );
    assert_eq!(blob.kept.lock().unwrap().requests, 0);
    approve(&pool).await;
    if !static_release {
        assert_eq!(
            world.post_json(FLEET, &list).await.status,
            StatusCode::FORBIDDEN
        );
        assert!(boxd.calls().is_empty());
        register(&store).await;
    }
    exercise_agent(world, boxd, list).await;
    pool.close().await;
    scratch.close().await;
}

async fn exercise_agent(world: World, boxd: FakeBoxd, list: Value) {
    let req = request(&"a".repeat(64));
    check_bad_scope(&world, &req).await;
    assert_eq!(
        world.post_json(MANAGED, &prepare()).await.status,
        StatusCode::FORBIDDEN
    );
    assert!(boxd.calls().is_empty());
    assert_eq!(
        world.post_json(FLEET, &list).await.json()["machines"],
        json!([])
    );
    boxd.state().claim_reply = Some(
        json!({"node_id":req["name"],"port":8080,"sealed":0,
        "protocol":2,"build":build()["build"]})
        .to_string(),
    );
    let answer = world.post_json(FLEET, &req).await;
    assert_eq!(answer.status, StatusCode::OK);
    assert!(!answer.text.contains(&"d".repeat(64)));
    assert_eq!(answer.headers[header::CACHE_CONTROL], "no-store");
    let machines = world.post_json(FLEET, &list).await.json();
    assert_eq!(machines["machines"][0]["labels"]["aura.install"], INSTALL);
    assert_eq!(
        machines["machines"][0]["labels"]["aura.agent"],
        req["agent"]
    );
    check_quota(&world, &req).await;
    assert_eq!(
        boxd.calls()
            .iter()
            .filter(|c| c.starts_with("CreateVm"))
            .count(),
        1
    );
}

async fn check_bad_scope(world: &World, req: &Value) {
    for field in ["name", "owner", "agent"] {
        let mut wrong = req.clone();
        wrong[field] = json!("other");
        assert_eq!(
            world.post_json(FLEET, &wrong).await.status,
            StatusCode::FORBIDDEN
        );
    }
}

#[tokio::test]
async fn malformed_or_unapproved_receipts_never_reach_boxd() {
    let Some(scratch) = Scratch::open().await else {
        return;
    };
    let pool = aura_db::connect(&scratch.config).await.unwrap();
    aura_db::migrate(&pool).await.unwrap();
    let blob = FakeBlob::start(Mode::Works).await;
    let store = blob.store(Duration::from_secs(2));
    let (world, boxd) = with_store(false, false, Some(pool.clone()), Some(store.clone())).await;
    approve(&pool).await;
    let list = json!({"action":"list","name":""});
    let path = format!("/{}", release::key(SHA).unwrap());
    let mut mismatch = build();
    mismatch["sha256"] = json!("b".repeat(64));
    let mut short = build();
    short["commit"] = json!("abcdef0");
    for bad in [mismatch, short, json!({})] {
        blob.kept
            .lock()
            .unwrap()
            .objects
            .insert(path.clone(), serde_json::to_vec(&bad).unwrap());
        assert_eq!(
            world.post_json(FLEET, &list).await.status,
            StatusCode::FORBIDDEN
        );
    }
    assert!(boxd.calls().is_empty());
    blob.kept.lock().unwrap().objects.clear();
    register(&store).await;
    // Static slots without their paired release map may not fall through.
    let (legacy, provider) = with_store(true, false, Some(pool.clone()), Some(store)).await;
    assert_eq!(
        legacy.post_json(FLEET, &list).await.status,
        StatusCode::FORBIDDEN
    );
    assert!(provider.calls().is_empty());
    pool.close().await;
    scratch.close().await;
}

#[tokio::test]
async fn registration_is_single_use_and_requires_an_eligible_holder_and_both_pins() {
    let blob = FakeBlob::start(Mode::Works).await;
    let store = blob.store(Duration::from_secs(2));
    let provider = FakeBoxd::new();
    let bytes = serde_json::to_vec(&build()).unwrap();
    let commit = "c".repeat(40);
    for (revision, sha) in [
        ("a".repeat(40), SHA.to_owned()),
        (commit.clone(), "b".repeat(64)),
    ] {
        assert!(release::stage(&store, &provider, &bytes, &revision, &sha)
            .await
            .is_err());
    }
    assert!(provider.calls().is_empty());
    let mut shared = FakeBoxd::holder(HOLDER);
    shared.shared = true;
    provider.put_machine(shared);
    assert!(release::stage(&store, &provider, &bytes, &commit, SHA)
        .await
        .is_err());
    assert_eq!(blob.kept.lock().unwrap().requests, 0);
    register(&store).await;
    provider.put_machine(FakeBoxd::holder(HOLDER));
    assert!(release::stage(&store, &provider, &bytes, &commit, SHA)
        .await
        .is_err());
    assert_eq!(
        blob.kept.lock().unwrap().pathnames,
        [release::key(SHA).unwrap()]
    );
}

async fn check_quota(world: &World, req: &Value) {
    for (action, expected) in [
        ("get", StatusCode::OK),
        ("ensure", StatusCode::FORBIDDEN),
        ("destroy", StatusCode::OK),
    ] {
        let body = json!({"action":action,"name":req["name"]});
        assert_eq!(world.post_json(FLEET, &body).await.status, expected);
    }
    for retry in [req.clone(), request(&"b".repeat(64))] {
        assert_eq!(
            world.post_json(FLEET, &retry).await.status,
            StatusCode::FORBIDDEN
        );
    }
}

#[tokio::test]
async fn only_self_inventory_explains_applicable_grants() {
    let Some(scratch) = Scratch::open().await else {
        return;
    };
    let pool = aura_db::connect(&scratch.config).await.unwrap();
    aura_db::migrate(&pool).await.unwrap();
    let (world, boxd) = configured(false, false, Some(pool.clone())).await;
    super::postgres::approve_two(&pool, SHA).await;
    let list = json!({"action":"list","name":""});
    // Runner grants without a matching link are indistinguishable from none.
    let missing = world.post_json(FLEET, &list).await;
    assert_eq!(missing.status, StatusCode::FORBIDDEN);
    assert_eq!(
        missing.json(),
        json!({"error": {
            "code":"FLEET_GRANT_MISSING", "message":"No enabled fleet grant applies to this account."
        }})
    );
    for invalid in [
        request(&"a".repeat(64)),
        json!({"action":"list","name":"other"}),
        json!({"action":"list","name":"","owner":"other"}),
    ] {
        assert_eq!(
            world.post_json(FLEET, &invalid).await.code(),
            "FLEET_REFUSED"
        );
    }
    world.linked(ALL, "write").await;
    grant(&pool, &"b".repeat(64)).await;
    let conflict = world.post_json(FLEET, &list).await;
    assert_eq!(conflict.status, StatusCode::FORBIDDEN);
    assert_eq!(
        conflict.json(),
        json!({"error": {
            "code":"FLEET_RELEASE_CONFLICT", "message":"Applicable fleet grants select different releases."
        }})
    );
    assert_eq!(
        world.post_json(MANAGED, &prepare()).await.code(),
        "FLEET_REFUSED"
    );
    assert!(boxd.calls().is_empty());
    pool.close().await;
    scratch.close().await;
}
