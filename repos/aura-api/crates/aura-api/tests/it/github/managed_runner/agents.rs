//! One running API, no GitHub link, no runner grants and no static roster.
use super::*;
use crate::{cloud_hub::SHA, schema::Scratch};

const INSTALL: &str = "0123456789ab";

async fn approve(db: &aura_db::PgPool) {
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
    .bind(SHA)
    .execute(tx.raw())
    .await
    .unwrap();
    sqlx::query("DROP POLICY fixture_seed ON agent_grants")
        .execute(tx.raw())
        .await
        .unwrap();
    tx.commit().await.unwrap();
}

fn request(agent: &str) -> Value {
    let hash = blake3::hash(agent.as_bytes()).to_hex();
    let name = format!("aura-agent-{INSTALL}-{}", &hash[..32]);
    let owner = blake3::hash(format!("aura-owner:zid:{USER}").as_bytes()).to_hex();
    json!({"action":"bootstrap","name":name,"agent":agent,"owner":&owner[..8]})
}

#[tokio::test]
async fn fresh_agent_can_list_bootstrap_and_clean_up_without_a_runner() {
    let Some(scratch) = Scratch::open().await else {
        return;
    };
    let pool = aura_db::connect(&scratch.config).await.unwrap();
    aura_db::migrate(&pool).await.unwrap();
    let (world, boxd) = configured(false, true, Some(pool.clone())).await;
    let list = json!({"action":"list","name":""});
    assert_eq!(
        world.post_json(FLEET, &list).await.status,
        StatusCode::FORBIDDEN
    );
    approve(&pool).await;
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
    pool.close().await;
    scratch.close().await;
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
