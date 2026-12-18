//! `/v1/cloud/vms` and `/v1/cloud/fleet` after B9: the one-request launch
//! is retired (410 `UPDATE_APP`); the machines it made, legacy rows, are
//! still read, slept, woken and destroyed.
mod diagnostics;
mod launches;
mod model;
use super::*;
use crate::cloud_hub::SHA;
use aura_api::cloud_hubs::boxd::Capture;
use aura_api::cloud_hubs::Makings;

const INSTALL: &str = "0123456789ab";
const PROJECT: &str = "cypher-asi/aura-harness";
const VMS: &str = "/v1/cloud/vms";

/// An old client's `/v1/cloud/fleet` `bootstrap` of an `aura-agent-*` slot.
fn request(agent: &str) -> Value {
    let hash = blake3::hash(agent.as_bytes()).to_hex();
    let name = format!("aura-agent-{INSTALL}-{}", &hash[..32]);
    json!({"action":"bootstrap","name":name,"agent":agent,"owner":primary().1})
}

/// The account's primary machine name and owner label.
fn primary() -> (String, String) {
    let owner = blake3::hash(format!("aura-owner:zid:{USER}").as_bytes()).to_hex();
    (format!("aura-vm-{}", &owner[..32]), owner[..8].to_owned())
}

/// The generation the retired path reserved the legacy row under.
const GENERATION: &str = "9999999999999999999999999999999999999999999999999999999999999999";

/// Seed a legacy row: the account's primary machine for member `a`, running,
/// with the labels the retired path gave it (`plan` adds a ChatGPT plan for
/// account `test-subject`), and its `account_vms` row, with no launch
/// record. Its name.
async fn legacy_row(world: &World, makings: &dyn Makings, boxd: &FakeBoxd, plan: bool) -> String {
    let tenant = world.tenant();
    let (name, owner) = primary();
    let mut labels = json!({
        "aura.user": tenant.user_id.to_string(), "aura.role": "agent",
        "aura.managed": "image-v1", "aura.owner": owner, "aura.install": INSTALL,
        "aura.agent": "a".repeat(64), "aura.release": SHA,
        "aura.build": build()["build"], "aura.commit": build()["commit"],
        "aura.generation": GENERATION,
    });
    if plan {
        labels["aura.plan"] = json!("chatgpt");
        let binding = blake3::hash(format!("{GENERATION}:test-subject").as_bytes());
        labels["aura.plan_binding"] = json!(binding.to_hex().to_string());
    }
    let mut vm = FakeBoxd::holder(&name);
    vm.labels = serde_json::from_value(labels).unwrap();
    boxd.put_machine(vm);
    assert!(makings.reserve_vm(tenant, &name, GENERATION).await.unwrap());
    name
}

fn image(blob: &FakeBlob, boxd: &FakeBoxd, digest: &str) {
    let snapshot = Capture {
        id: "snapshot:1".into(),
        name: "verified".into(),
        version: 1,
    };
    let receipt = json!({"sha256":digest,"commit":build()["commit"],"build":build()["build"],"snapshot":snapshot});
    boxd.state().captures.insert(snapshot.id.clone(), snapshot);
    let mut kept = blob.kept.lock().unwrap();
    kept.objects.insert(
        "/cloud-images/v1/main.json".into(),
        json!({"run":1,"attempt":1,"sha256":SHA})
            .to_string()
            .into_bytes(),
    );
    kept.objects.insert(
        format!("/cloud-images/v1/builds/{SHA}.json"),
        receipt.to_string().into_bytes(),
    );
}

/// An old client's `/v1/cloud/fleet` `bootstrap` answers 410 whatever it
/// carries, before any account lookup, GitHub check or boxd call.
#[tokio::test]
async fn fleet_bootstrap_is_retired() {
    let memory = Arc::new(MemoryMakings::default());
    let blob = FakeBlob::start(Mode::Works).await;
    let store = Some(blob.store(Duration::from_secs(2)));
    let (world, boxd) = with_makings(false, false, None, store, memory.clone(), &[]).await;
    let before = boxd.calls();
    let mut odd = request(&"a".repeat(64));
    odd["install"] = json!(INSTALL);
    odd["unexpected"] = json!([1, 2]);
    for req in [request(&"a".repeat(64)), json!({"action":"bootstrap"}), odd] {
        let answer = world.post_json(FLEET, &req).await;
        assert_eq!(answer.status, StatusCode::GONE, "{}", answer.text);
        assert_eq!(answer.code(), "UPDATE_APP");
        let error = &answer.json()["error"];
        assert_eq!(error["next"], "update_app");
        assert!(error["message"].as_str().is_some_and(|m| !m.is_empty()));
        assert_eq!(error["request_id"].as_str().map(str::len), Some(32));
        assert_eq!(answer.headers[header::CACHE_CONTROL], "no-store");
    }
    assert_eq!(boxd.calls(), before);
    assert!(memory.reserved_tenants().is_empty());
    assert!(
        world.accounts.tenants.lock().unwrap().is_empty(),
        "no sign-in"
    );
    // The kept actions still answer as they did.
    assert_empty_inventory(&world).await;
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

#[tokio::test]
async fn historical_binding_is_cleanup_only_even_for_writer_with_active_vm() {
    let Some(scratch) = crate::schema::Scratch::open().await else {
        return;
    };
    let pool = aura_db::connect(&scratch.config).await.unwrap();
    aura_db::migrate(&pool).await.unwrap();
    let blob = FakeBlob::start(Mode::Works).await;
    let (world, boxd) = with_store(
        false,
        false,
        Some(pool.clone()),
        Some(blob.store(Duration::from_secs(2))),
    )
    .await;
    world.linked(ALL, "write").await;
    world
        .fake
        .install(6, "cypher-asi", ALL, &[(1_127_937_869, PROJECT)]);
    world.fake.set_role(PROJECT, "octo", 7, "write");
    image(&blob, &boxd, SHA);
    let makings = aura_api::cloud_hubs::PgMakings::new(pool.clone());
    let active = legacy_row(&world, &makings, &boxd, false).await;
    let old = seed_historical(&pool, &boxd).await;
    let before = boxd.calls();
    assert_eq!(
        world
            .post_json(FLEET, &json!({"action":"wake","name":old}))
            .await
            .code(),
        "FLEET_REFUSED"
    );
    assert_eq!(boxd.calls(), before);
    for action in ["get", "destroy"] {
        assert_eq!(
            world
                .post_json(FLEET, &json!({"action":action,"name":old}))
                .await
                .status,
            StatusCode::OK
        );
    }
    assert!(boxd.state().machines.contains_key(&active));
    pool.close().await;
    scratch.close().await;
}

async fn seed_historical(pool: &aura_db::PgPool, boxd: &FakeBoxd) -> String {
    let tenant = aura_db::ensure_personal_org(pool, USER).await.unwrap();
    let mut tx = aura_db::TenantTx::begin(pool, tenant).await.unwrap();
    let agent = "e".repeat(64);
    let req = request(&agent);
    let name = req["name"].as_str().unwrap();
    sqlx::query("CREATE POLICY fixture_seed ON agent_grants FOR INSERT WITH CHECK (true)")
        .execute(tx.raw())
        .await
        .unwrap();
    sqlx::query("INSERT INTO agent_grants(org_id,user_id,install,release_sha,enabled) VALUES($1,$2,$3,$4,true)")
        .bind(tenant.org_id).bind(tenant.user_id).bind(INSTALL).bind(SHA).execute(tx.raw()).await.unwrap();
    sqlx::query("INSERT INTO agent_bindings(slot,org_id,user_id,install,release_sha,agent,machine) SELECT slot,org_id,user_id,install,release_sha,$1,$2 FROM agent_grants")
        .bind(&agent).bind(name).execute(tx.raw()).await.unwrap();
    sqlx::query("DROP POLICY fixture_seed ON agent_grants")
        .execute(tx.raw())
        .await
        .unwrap();
    tx.commit().await.unwrap();
    let mut vm = FakeBoxd::holder(name);
    vm.status = aura_api::cloud_hubs::boxd::VmStatus::Stopped;
    vm.labels=serde_json::from_value(json!({"aura.user":tenant.user_id.to_string(),"aura.role":"agent","aura.managed":"fleet-v1","aura.install":INSTALL,"aura.agent":agent,"aura.owner":req["owner"],"aura.release":SHA})).unwrap();
    boxd.put_machine(vm);
    name.into()
}
