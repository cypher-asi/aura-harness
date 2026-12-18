//! Exercise the authenticated HTTP boundary with synthetic plan data only.
use super::*;

/// A writer's account with a running legacy row (with a ChatGPT plan when
/// `plan`), and the old client's model request for it.
async fn setup(plan: bool) -> (FakeBlob, World, FakeBoxd, Value) {
    let memory = Arc::new(MemoryMakings::default());
    let blob = FakeBlob::start(Mode::Works).await;
    let store = Some(blob.store(Duration::from_secs(2)));
    let (world, boxd) = with_makings(false, false, None, store, memory.clone(), &[]).await;
    world.linked(ALL, "write").await;
    world
        .fake
        .install(6, "cypher-asi", ALL, &[(1_127_937_869, PROJECT)]);
    world.fake.set_role(PROJECT, "octo", 7, "write");
    let name = legacy_row(&world, memory.as_ref(), &boxd, plan).await;
    let req = json!({
        "action":"model","name":name,"generation":GENERATION,"agent":"a".repeat(64),
        "route":{"kind":"plan","plan":{"provider":"chatgpt","access_token":"synthetic-next","account_id":"test-subject"}}
    });
    (blob, world, boxd, req)
}

#[tokio::test]
async fn rotation_requires_same_generation_agent_provider_and_account() {
    let (_blob, world, boxd, rotate) = setup(true).await;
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
    assert!(!response.text.contains("synthetic"));
    let destroy = json!({"action":"destroy","name":rotate["name"]});
    assert_eq!(world.post_json(VMS, &destroy).await.status, StatusCode::OK);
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
        1
    );
    assert!(calls.last().unwrap().starts_with("RemovePlanSecret "));
    assert!(!calls.join("\n").contains("synthetic"));
}

#[tokio::test]
async fn gateway_grant_is_short_lived_and_names_only_the_gateway_audience() {
    use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine};
    let (_blob, world, _boxd, mut grant) = setup(false).await;
    grant["route"] = json!({"kind":"gateway"});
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
    assert_eq!(claims["agent"], grant["agent"]);
    assert_eq!(claims["sub"], USER);
    assert_eq!(
        claims["exp"].as_u64().unwrap() - claims["iat"].as_u64().unwrap(),
        900
    );
    assert_eq!(body["expires_in"], 900);
}

#[tokio::test]
async fn malformed_grants_never_echo_input_or_reach_boxd() {
    let (_blob, world, boxd, mut req) = setup(true).await;
    let before = boxd.calls();
    req["route"]["plan"]["provider"] = json!("sensitive-invalid-value");
    let answer = world.post_json(VMS, &req).await;
    assert_eq!(answer.code(), "INVALID_VM_REQUEST");
    assert!(!answer.text.contains("sensitive"));
    assert_eq!(boxd.calls(), before);
}
