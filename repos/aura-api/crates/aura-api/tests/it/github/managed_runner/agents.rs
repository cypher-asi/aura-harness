//! Legacy bootstrap validates the desktop request but restores the account image.
mod diagnostics;
mod launches;
mod model;
use super::*;
use crate::cloud_hub::SHA;
use aura_api::cloud_hubs::boxd::Capture;

const INSTALL: &str = "0123456789ab";
const PROJECT: &str = "cypher-asi/aura-harness";
const VMS: &str = "/v1/cloud/vms";

fn request(agent: &str) -> Value {
    let hash = blake3::hash(agent.as_bytes()).to_hex();
    let name = format!("aura-agent-{INSTALL}-{}", &hash[..32]);
    let owner = blake3::hash(format!("aura-owner:zid:{USER}").as_bytes()).to_hex();
    json!({"action":"bootstrap","name":name,"agent":agent,"owner":&owner[..8]})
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

/// Export only synthetic data for scripts/legacy-startup.sh. Check probe auth
/// against what the node received, independently of the client response.
#[tokio::test]
#[ignore = "requires the historical client runner"]
async fn export_legacy_startup_exchange() {
    let path = std::env::var_os("AURA_TEST_LEGACY_EXCHANGE").unwrap();
    let blob = FakeBlob::start(Mode::Works).await;
    let (world, boxd) =
        with_store(false, false, None, Some(blob.store(Duration::from_secs(2)))).await;
    world.linked(ALL, "write").await;
    world
        .fake
        .install(6, "cypher-asi", ALL, &[(1_127_937_869, PROJECT)]);
    world.fake.set_role(PROJECT, "octo", 7, "write");
    image(&blob, &boxd, SHA);
    let req = request(&"a".repeat(64));
    boxd.state().claim_reply = Some(
        json!({"node_id":req["name"],"port":8080,"protocol":2,"sealed":0,"build":build()["build"]})
            .to_string(),
    );
    let answer = world.post_json(FLEET, &req).await;
    assert_eq!(answer.status, StatusCode::OK);
    let claim: Value = {
        let state = boxd.state();
        let (_, input) = state
            .stdins
            .iter()
            .find(|(cmd, _)| cmd.ends_with("node claim --stdin"))
            .unwrap();
        serde_json::from_slice(input).unwrap()
    };
    let exchange = json!({"request":req, "response":answer.json(), "token":claim["node_token"], "build":build()["build"]});
    tokio::task::spawn_blocking(move || {
        let file = std::fs::File::create_new(path).unwrap();
        serde_json::to_writer(file, &exchange).unwrap();
    })
    .await
    .unwrap();
}

#[tokio::test]
async fn legacy_bootstrap_uses_the_verified_account_image_without_grants() {
    let blob = FakeBlob::start(Mode::Works).await;
    let (world, boxd) =
        with_store(false, false, None, Some(blob.store(Duration::from_secs(2)))).await;
    let req = request(&"a".repeat(64));
    assert_empty_inventory(&world).await;
    let before = boxd.calls();
    assert_eq!(world.post_json(FLEET, &req).await.code(), "FLEET_REFUSED");
    world.linked(ALL, "write").await;
    world
        .fake
        .install(6, "cypher-asi", ALL, &[(1_127_937_869, PROJECT)]);
    world.fake.set_role(PROJECT, "octo", 7, "read");
    assert_eq!(world.post_json(FLEET, &req).await.code(), "FLEET_REFUSED");
    world.fake.set_role(PROJECT, "octo", 7, "write");
    for digest in [None, Some("b".repeat(64))] {
        if let Some(digest) = digest {
            image(&blob, &boxd, &digest);
        }
        assert_eq!(
            world.post_json(FLEET, &req).await.code(),
            "HUB_RELEASE_UNAVAILABLE"
        );
    }
    image(&blob, &boxd, SHA);
    for (field, value) in [
        (
            "name",
            req["name"].as_str().unwrap().replace(INSTALL, "nothex"),
        ),
        (
            "name",
            request(&"b".repeat(64))["name"].as_str().unwrap().into(),
        ),
        ("agent", "invalid".into()),
        ("owner", "wrong".into()),
    ] {
        let mut invalid = req.clone();
        invalid[field] = json!(value);
        assert_eq!(
            world.post_json(FLEET, &invalid).await.code(),
            "FLEET_REFUSED"
        );
    }
    assert_eq!(boxd.calls(), before);
    launch_and_check_capacity(&world, &boxd, &req).await;
}

async fn launch_and_check_capacity(world: &World, boxd: &FakeBoxd, req: &Value) {
    let selected = world
        .post_json(VMS, &json!({"action":"select"}))
        .await
        .json();
    let owner = blake3::hash(format!("aura-owner:zid:{USER}").as_bytes()).to_hex();
    let name = format!("aura-vm-{}", &owner[..32]);
    assert_eq!(selected["name"], name);
    assert_eq!(selected["sha256"], SHA);
    let native = json!({"action":"bootstrap","name":name,"agent":"b".repeat(64),"install":"another","owner":req["owner"],"sha256":SHA});
    let name = req["name"].as_str().unwrap();
    boxd.state().claim_reply = Some(
        json!({"node_id":"{machine}","port":8080,"protocol":2,"sealed":0,"build":selected["build"]})
            .to_string(),
    );
    let answer = world.post_json(FLEET, req).await;
    assert_eq!(answer.status, StatusCode::OK, "{}", answer.text);
    accepted_by_legacy_client(&answer.json(), req);
    assert_eq!(answer.headers[header::CACHE_CONTROL], "no-store");
    assert!(boxd
        .calls()
        .contains(&format!("BuildMachine {name} snapshot:1")));
    assert_eq!(
        world.post_json(VMS, &native).await.code(),
        "VM_SLOT_OCCUPIED"
    );
    let retry = request(&"b".repeat(64));
    assert_eq!(world.post_json(FLEET, &retry).await.code(), "FLEET_REFUSED");
    let list = world
        .post_json(FLEET, &json!({"action":"list","name":""}))
        .await
        .json();
    let rows = list["machines"].as_array().unwrap();
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0]["name"], name);
    let labels = &rows[0]["labels"];
    assert_eq!(labels["aura.managed"], "image-v1");
    assert_eq!(labels["aura.agent"], req["agent"]);
    assert_eq!(labels["aura.install"], INSTALL);
    assert_eq!(labels["aura.release"], SHA);
    assert_eq!(
        world
            .post_json(FLEET, &json!({"action":"destroy","name":name}))
            .await
            .status,
        StatusCode::OK
    );
    assert_empty_inventory(world).await;
    race(world, boxd, req, &native).await;
}

async fn race(world: &World, boxd: &FakeBoxd, legacy: &Value, native: &Value) {
    let before = boxd.calls().len();
    let (a, b) = tokio::join!(world.post_json(FLEET, legacy), world.post_json(VMS, native));
    let (winner, loser) = if a.status == StatusCode::OK {
        (a, b)
    } else {
        (b, a)
    };
    assert_eq!(winner.status, StatusCode::OK);
    let loser = loser.code();
    let loser = loser.as_str().unwrap_or_default();
    if winner.json()["machines"][0]["name"] == legacy["name"] {
        // The native request meets the legacy reservation either at its
        // stale-pin check (occupied) or, when the reservation lands just
        // after that check, when it chooses a slot (no free slot). Both
        // refuse before anything is made.
        assert!(
            ["VM_SLOT_OCCUPIED", "VM_CAPACITY_EXHAUSTED"].contains(&loser),
            "{loser}"
        );
    } else {
        assert_eq!(loser, "FLEET_REFUSED");
    }
    assert_eq!(
        boxd.calls()[before..]
            .iter()
            .filter(|call| call.starts_with("BuildMachine "))
            .count(),
        1
    );
    assert_eq!(
        world
            .post_json(
                VMS,
                &json!({"action":"destroy","name":winner.json()["machines"][0]["name"]})
            )
            .await
            .status,
        StatusCode::OK
    );
}

// Receipt::validate from d81d14fa9^ checks these together before sending a bearer.
fn accepted_by_legacy_client(receipt: &Value, req: &Value) {
    let [slot] = receipt["machines"].as_array().unwrap().as_slice() else {
        panic!("one slot required")
    };
    let name = req["name"].as_str().unwrap();
    assert_eq!(slot["name"], name);
    assert_eq!(slot["domain"], format!("{name}.boxd.sh"));
    assert_eq!(slot["status"], "running");
    assert_eq!(slot["labels"]["aura.owner"], req["owner"]);
    assert_eq!(slot["labels"]["aura.agent"], req["agent"]);
    assert_eq!(slot["labels"]["aura.role"], "agent");
    assert_eq!(slot["labels"]["aura.release"], SHA);
    assert_eq!(receipt["build"], build()["build"]);
    assert_eq!(
        receipt["claimed"],
        json!({"node_id":name,"build":build()["build"],"port":8080,"protocol":2,"sealed":0,"tools":[]})
    );
    let token = receipt["node_token"].as_str().unwrap();
    assert_eq!(token.len(), 64);
    assert!(token.bytes().all(|b| matches!(b,b'0'..=b'9'|b'a'..=b'f')));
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
    let req = request(&"a".repeat(64));
    launch_and_check_capacity(&world, &boxd, &req).await;
    assert_eq!(world.post_json(FLEET, &req).await.status, StatusCode::OK);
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
    assert!(boxd
        .state()
        .machines
        .contains_key(req["name"].as_str().unwrap()));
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
