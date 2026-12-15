//! Legacy bootstrap validates the desktop request but restores the account image.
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
    boxd.state().claim_reply = Some(
        json!({"node_id":name,"port":8080,"protocol":2,"sealed":0,"build":selected["build"]})
            .to_string(),
    );
    let answer = world.post_json(FLEET, req).await;
    assert_eq!(answer.status, StatusCode::OK, "{}", answer.text);
    assert_eq!(answer.headers[header::CACHE_CONTROL], "no-store");
    assert!(boxd
        .calls()
        .contains(&format!("BuildMachine {name} snapshot:1")));
    let native = json!({"action":"bootstrap","name":name,"agent":"b".repeat(64),"install":"another","owner":req["owner"],"sha256":SHA});
    for (path, retry) in [(VMS, native), (FLEET, request(&"b".repeat(64)))] {
        assert_eq!(world.post_json(path, &retry).await.code(), "FLEET_REFUSED");
    }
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
