//! Exercise the authenticated HTTP boundary with synthetic plan data only.
use super::*;

async fn setup() -> (FakeBlob, World, FakeBoxd, Value) {
    let blob = FakeBlob::start(Mode::Works).await;
    let (world, boxd) =
        with_store(false, false, None, Some(blob.store(Duration::from_secs(2)))).await;
    world.linked(ALL, "write").await;
    world
        .fake
        .install(6, "cypher-asi", ALL, &[(1_127_937_869, PROJECT)]);
    world.fake.set_role(PROJECT, "octo", 7, "write");
    image(&blob, &boxd, SHA);
    let owner = blake3::hash(format!("aura-owner:zid:{USER}").as_bytes()).to_hex();
    boxd.state().claim_reply = Some(
        json!({"node_id":"{machine}","port":8080,"protocol":2,"sealed":0,"build":build()["build"]})
            .to_string(),
    );
    let req = json!({
        "action":"bootstrap","name":format!("aura-vm-{}", &owner[..32]),
        "agent":"b".repeat(64),"install":INSTALL,"owner":&owner[..8],"sha256":SHA,
        "plan":{"provider":"chatgpt","access_token":"synthetic-access","account_id":"test-subject"}
    });
    (blob, world, boxd, req)
}

#[tokio::test]
async fn rotation_requires_same_generation_agent_provider_and_account() {
    let (_blob, world, boxd, req) = setup().await;
    let answer = world.post_json(VMS, &req).await;
    assert_eq!(answer.status, StatusCode::OK);
    assert!(!answer.text.contains("synthetic-access"));
    assert!(!answer.text.contains("test-subject"));
    let generation = &answer.json()["machines"][0]["labels"]["aura.generation"];
    let rotate = json!({
        "action":"model","name":req["name"],"generation":generation,"agent":req["agent"],
        "route":{"kind":"plan","plan":{"provider":"chatgpt","access_token":"synthetic-next","account_id":"test-subject"}}
    });
    for (pointer, value) in [
        ("/generation", json!("1".repeat(64))),
        ("/agent", json!("2".repeat(64))),
        ("/route/plan/account_id", json!("another")),
        (
            "/route/plan",
            json!({"provider":"claude","access_token":"synthetic-next"}),
        ),
    ] {
        let mut wrong = rotate.clone();
        *wrong.pointer_mut(pointer).unwrap() = value;
        assert_eq!(world.post_json(VMS, &wrong).await.code(), "VM_MODEL_DENIED");
    }
    let response = world.post_json(VMS, &rotate).await;
    assert_eq!(response.json(), json!({"ok":true}));
    assert_eq!(response.headers[header::CACHE_CONTROL], "no-store");
    let cancel = json!({"action":"cancel","name":req["name"],"generation":generation});
    assert_eq!(world.post_json(VMS, &cancel).await.status, StatusCode::OK);
    assert_eq!(
        world.post_json(VMS, &rotate).await.code(),
        "VM_MODEL_DENIED"
    );
    let calls = boxd.calls();
    assert_eq!(
        calls
            .iter()
            .filter(|s| s.starts_with("SetPlanSecret "))
            .count(),
        2
    );
    assert!(!calls.join("\n").contains("synthetic"));
}

#[tokio::test]
async fn gateway_grant_is_short_lived_and_names_only_the_gateway_audience() {
    use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine};
    let (_blob, world, _boxd, mut req) = setup().await;
    req["plan"] = Value::Null;
    let receipt = world.post_json(VMS, &req).await.json();
    let grant = json!({
        "action":"model","name":req["name"],"agent":req["agent"],"route":{"kind":"gateway"},
        "generation":receipt["machines"][0]["labels"]["aura.generation"]
    });
    let response = world.post_json(VMS, &grant).await;
    assert_eq!(response.status, StatusCode::OK);
    assert_eq!(response.headers[header::CACHE_CONTROL], "no-store");
    let body = response.json();
    let jwt = body["token"].as_str().unwrap();
    let payload = URL_SAFE_NO_PAD
        .decode(jwt.split('.').nth(1).unwrap())
        .unwrap();
    let claims: Value = serde_json::from_slice(&payload).unwrap();
    assert_eq!(claims["aud"], "aura-gateway");
    assert_eq!(claims["agent"], req["agent"]);
    assert_eq!(claims["sub"], USER);
    assert_eq!(
        claims["exp"].as_u64().unwrap() - claims["iat"].as_u64().unwrap(),
        900
    );
    assert_eq!(body["expires_in"], 900);
}

#[tokio::test]
async fn malformed_grants_never_echo_input_or_reach_boxd() {
    let (_blob, world, boxd, mut req) = setup().await;
    let before = boxd.calls();
    req["plan"]["provider"] = json!("sensitive-invalid-value");
    let answer = world.post_json(VMS, &req).await;
    assert_eq!(answer.code(), "INVALID_VM_REQUEST");
    assert!(!answer.text.contains("sensitive"));
    assert_eq!(boxd.calls(), before);
}

#[tokio::test]
async fn reserved_legacy_member_can_switch_to_gateway_only_for_its_allocation() {
    let (_blob, world, _boxd, native) = setup().await;
    let req = request(&"a".repeat(64));
    let answer = world.post_json(FLEET, &req).await;
    assert_eq!(answer.status, StatusCode::OK);
    let grant = json!({
        "action":"model","name":req["name"],"agent":req["agent"],"route":{"kind":"gateway"},
        "generation":answer.json()["machines"][0]["labels"]["aura.generation"]
    });
    let response = world.post_json(VMS, &grant).await;
    assert_eq!(response.status, StatusCode::OK);
    assert_eq!(response.json()["expires_in"], 900);
    for (field, value) in [
        ("generation", json!("1".repeat(64))),
        ("agent", native["agent"].clone()),
        ("name", request(&"b".repeat(64))["name"].clone()),
        ("route", json!({"kind":"plan","plan":native["plan"]})),
    ] {
        let mut wrong = grant.clone();
        wrong[field] = value;
        let denied = world.post_json(VMS, &wrong).await;
        assert_eq!(denied.code(), "VM_MODEL_DENIED");
        let reason = if field == "route" {
            "selected plan"
        } else {
            "VM allocation"
        };
        assert!(denied.text.contains(reason));
        assert!(!denied.text.contains("synthetic-access"));
        assert!(!denied.text.contains("test-subject"));
    }
}
