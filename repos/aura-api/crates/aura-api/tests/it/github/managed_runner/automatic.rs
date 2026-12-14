//! No static catalog or blob registration: the provider supplies new builds.
use super::*;
use crate::schema::Scratch;

async fn enroll(pool: &aura_db::PgPool, id: &str) -> String {
    let tenant = aura_db::ensure_personal_org(pool, USER).await.unwrap();
    let mut tx = aura_db::TenantTx::begin(pool, tenant).await.unwrap();
    sqlx::query("CREATE POLICY fixture_seed ON fleet_channels FOR INSERT WITH CHECK (true)")
        .execute(tx.raw())
        .await
        .unwrap();
    let pin = sqlx::query_scalar(
        "INSERT INTO fleet_channels (org_id,user_id,holder,instance_id,enabled)
         VALUES ($1,$2,$3,$4,true) RETURNING pin",
    )
    .bind(tenant.org_id)
    .bind(tenant.user_id)
    .bind(HOLDER)
    .bind(id)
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

fn receipt() -> Value {
    let mut r = build();
    r["protocol"] = json!(2);
    r["repository_id"] = json!(1_127_937_869);
    r["target"] = json!("main");
    r
}

#[tokio::test]
async fn only_new_machines_follow_the_channel() {
    let Some(scratch) = Scratch::open().await else {
        return;
    };
    let pool = aura_db::connect(&scratch.config).await.unwrap();
    aura_db::migrate(&pool).await.unwrap();
    let (world, boxd) = configured(false, false, Some(pool.clone())).await;
    world.linked(ALL, "write").await;
    let pin = enroll(&pool, "fake:1").await;
    postgres::approve_two(&pool, &pin).await;
    agents::grant(&pool, &pin).await;
    for invalid in [Value::Null, json!(3)] {
        let mut bad = receipt();
        bad["protocol"] = invalid;
        boxd.state().main_release = Some(bad.to_string());
        assert_ne!(
            world.post_json(MANAGED, &prepare()).await.status,
            StatusCode::OK
        );
    }
    assert!(!boxd.calls().iter().any(|c| c.starts_with("CreateVm")));
    boxd.state().main_release = Some(receipt().to_string());
    guest(&boxd, &name(), "fake:2", &prepare());
    let first = world.post_json(MANAGED, &prepare()).await;
    assert_eq!(first.status, StatusCode::OK, "{}", first.text);
    next_release(&world, &boxd).await;
    pool.close().await;
    scratch.close().await;
}

async fn next_release(world: &World, boxd: &FakeBoxd) {
    let mut next = receipt();
    next["commit"] = json!("e".repeat(40));
    next["sha256"] = json!("f".repeat(64));
    next["build"] = json!("9".repeat(16));
    boxd.state().main_release = Some(next.to_string());
    let req = agents::request(&"a".repeat(64));
    boxd.state().claim_reply = Some(
        json!({"node_id":req["name"],"port":8080,"sealed":0,
            "protocol":2,"build":next["build"]})
        .to_string(),
    );
    let agent = world.post_json(FLEET, &req).await;
    assert_eq!(agent.status, StatusCode::OK, "{}", agent.text);
    assert!(!agent.text.contains(&"d".repeat(64)));
    boxd.state().main_release = None;
    guest(boxd, &name(), "fake:2", &prepare());
    let old = world.post_json(MANAGED, &prepare()).await;
    assert_eq!(old.status, StatusCode::OK, "{}", old.text);
    let list = world
        .post_json(FLEET, &json!({"action":"list","name":""}))
        .await
        .json();
    let rows = list["machines"].as_array().unwrap();
    assert_eq!(rows.len(), 2);
    for (machine, digest) in [
        (json!(name()), &build()["sha256"]),
        (req["name"].clone(), &next["sha256"]),
    ] {
        let row = rows.iter().find(|m| m["name"] == machine).unwrap();
        assert_eq!(&row["labels"]["aura.release"], digest);
    }
}

#[tokio::test]
async fn a_replacement_provider_cannot_publish_by_name() {
    let Some(scratch) = Scratch::open().await else {
        return;
    };
    let pool = aura_db::connect(&scratch.config).await.unwrap();
    aura_db::migrate(&pool).await.unwrap();
    let (world, boxd) = configured(false, false, Some(pool.clone())).await;
    let pin = enroll(&pool, "different-id").await;
    agents::grant(&pool, &pin).await;
    boxd.state().main_release = Some(receipt().to_string());
    let req = agents::request(&"a".repeat(64));
    assert_eq!(
        world.post_json(FLEET, &req).await.status,
        StatusCode::FORBIDDEN
    );
    assert!(!boxd
        .calls()
        .iter()
        .any(|c| c.starts_with("CreateVm") || c.contains("main-v1.json")));
    pool.close().await;
    scratch.close().await;
}
