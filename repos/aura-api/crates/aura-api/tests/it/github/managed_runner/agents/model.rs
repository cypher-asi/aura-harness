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

// Force a real switch, even when both accounts use ChatGPT.
fn other_account(req: &Value) -> Value {
    let mut plan = req["plan"].clone();
    plan["account_id"] = json!("different-account");
    plan
}

#[tokio::test]
async fn selecting_the_launch_account_renews_in_place_even_on_an_older_node() {
    let (_blob, world, boxd, req) = setup().await;
    let receipt = world.post_json(VMS, &req).await.json();
    let labels = &receipt["machines"][0]["labels"];
    let mut select = json!({"action":"model","name":req["name"],"agent":req["agent"],
        "generation":labels["aura.generation"],
        "route":{"kind":"select","revision":0,"plan":req["plan"]}});
    select["route"]["plan"]["access_token"] = json!("synthetic-new");
    boxd.state().old_node = true;
    let before = boxd.calls().len();
    let op = "SetPlanSecret";
    boxd.fail_next(op, aura_api::cloud_hubs::BoxdError::PermissionDenied { op });
    let failed = world.post_json(VMS, &select).await;
    assert_eq!(failed.code(), "VM_MODEL_DENIED");
    assert_eq!(failed.json()["error"]["model_reason"], "grant_activation");
    for _ in 0..2 {
        assert_eq!(
            world.post_json(VMS, &select).await.json(),
            json!({"ok":true,"revision":0})
        );
    }
    let get = json!({"action":"get","name":req["name"]});
    assert_eq!(
        &world.post_json(VMS, &get).await.json()["machines"][0]["labels"],
        labels
    );
    let calls = boxd.calls();
    let original = calls[..before]
        .iter()
        .find(|s| s.starts_with("SetPlanSecret "))
        .unwrap();
    assert!(calls[before..]
        .iter()
        .all(|s| s.starts_with("GetVm ") || s == original));
    assert!(!calls.join(" ").contains("synthetic"));
    select["route"]["plan"] = other_account(&req);
    assert_eq!(
        world.post_json(VMS, &select).await.code(),
        "VM_MODEL_DENIED"
    );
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

#[tokio::test]
async fn switch_on_reserved_member_preserves_allocation_and_revokes_old_plan() {
    let (_blob, world, boxd, req) = setup().await;
    let receipt = world.post_json(VMS, &req).await.json();
    let generation = &receipt["machines"][0]["labels"]["aura.generation"];
    let mut switch = json!({"action":"model","name":req["name"],"agent":req["agent"],
        "generation":generation,"route":{"kind":"select","revision":0,
        "plan":{"provider":"claude","access_token":"synthetic-claude"}}});
    let first = world.post_json(VMS, &switch).await;
    assert_eq!(first.json(), json!({"ok":true,"revision":1}));
    assert_eq!(first.headers[header::CACHE_CONTROL], "no-store");
    let before = boxd.calls();
    assert_eq!(
        world.post_json(VMS, &switch).await.code(),
        "VM_MODEL_DENIED"
    );
    assert!(!boxd.calls()[before.len()..]
        .iter()
        .any(|call| call.contains("Plan")));
    switch["route"] = json!({"kind":"select","revision":1,"plan":null});
    let gateway = world.post_json(VMS, &switch).await.json();
    assert_eq!(gateway["revision"], 2);
    assert_eq!(gateway["expires_in"], 900);
    switch["route"] = json!({"kind":"select","revision":2,"plan":req["plan"]});
    switch["route"]["plan"]["account_id"] = json!("new-account");
    assert_eq!(
        world.post_json(VMS, &switch).await.json(),
        json!({"ok":true,"revision":3})
    );
    let view = world
        .post_json(VMS, &json!({"action":"get","name":req["name"]}))
        .await
        .json();
    let labels = &view["machines"][0]["labels"];
    assert_eq!(&labels["aura.generation"], generation);
    assert_eq!(labels["aura.agent"], req["agent"]);
    assert_eq!(labels["aura.plan"], "chatgpt");
    assert!(!view.to_string().contains("new-account"));
    check_revocation(&boxd);
}

fn check_revocation(boxd: &FakeBoxd) {
    let calls = boxd.calls();
    assert_eq!(
        calls
            .iter()
            .filter(|s| s.starts_with("RemovePlanSecret "))
            .count(),
        2
    );
    assert!(!calls
        .iter()
        .any(|s| s.contains("DestroyVm") || s.contains("synthetic")));
    assert!(boxd
        .state()
        .stdins
        .iter()
        .all(|(_, stdin)| !String::from_utf8_lossy(stdin).contains("synthetic-")));
}

#[tokio::test]
async fn rejected_switch_leaves_files_reachable_and_does_not_authorize_another_route() {
    let (_blob, world, boxd, req) = setup().await;
    let receipt = world.post_json(VMS, &req).await.json();
    let generation = &receipt["machines"][0]["labels"]["aura.generation"];
    let switch = json!({"action":"model","name":req["name"],"agent":req["agent"],
        "generation":generation,"route":{"kind":"select","revision":0,"plan":other_account(&req)}});
    for (pointer, value) in [
        ("/agent", json!("c".repeat(64))),
        ("/generation", json!("f".repeat(64))),
        ("/route/revision", json!(1)),
        ("/route/plan/access_token", json!("bad grant")),
    ] {
        let mut wrong = switch.clone();
        *wrong.pointer_mut(pointer).unwrap() = value;
        assert_eq!(world.post_json(VMS, &wrong).await.code(), "VM_MODEL_DENIED");
    }
    assert!(!boxd.calls().iter().any(|s| s.starts_with("SwitchPlan")));
    let op = "SwitchPlan";
    boxd.fail_next(op, aura_api::cloud_hubs::BoxdError::PermissionDenied { op });
    let before = boxd.calls().len();
    let denied = world.post_json(VMS, &switch).await;
    assert_eq!(denied.status, StatusCode::FORBIDDEN);
    assert_eq!(denied.code(), "VM_MODEL_DENIED");
    assert!(!boxd.calls()[before..]
        .iter()
        .any(|call| call.contains("--model-only")));
    assert_eq!(
        world.post_json(VMS, &switch).await.json(),
        json!({"ok":true,"revision":1})
    );
}

#[tokio::test]
async fn listener_refusal_requires_fresh_revision_on_the_same_allocation() {
    for stale_ack in [false, true] {
        let (_blob, world, boxd, req) = setup().await;
        let receipt = world.post_json(VMS, &req).await.json();
        let generation = &receipt["machines"][0]["labels"]["aura.generation"];
        let mut switch = json!({"action":"model","name":req["name"],"agent":req["agent"],
            "generation":generation,"route":{"kind":"select","revision":0,"plan":other_account(&req)}});
        if stale_ack {
            boxd.state().next_model_ack = Some(0);
        } else {
            let op = "Exec";
            let lost = aura_api::cloud_hubs::BoxdError::PermissionDenied { op };
            boxd.fail_exec("--model-only", lost);
        }
        let before = boxd.calls().len();
        let denied = world.post_json(VMS, &switch).await;
        assert_eq!(denied.status, StatusCode::FORBIDDEN);
        assert_eq!(denied.code(), "VM_MODEL_DENIED");
        assert!(!denied.text.contains("synthetic"));
        assert_eq!(
            world.post_json(VMS, &switch).await.code(),
            "VM_MODEL_DENIED"
        );
        // Only the inert staging write, never activation or a second attempt.
        assert_eq!(
            boxd.calls()[before..]
                .iter()
                .filter(|s| s.starts_with("SetPlanSecret "))
                .count(),
            1
        );
        retry_from_current_revision(&world, &req, generation, &mut switch).await;
        check_revocation(&boxd);
    }
}

async fn retry_from_current_revision(
    world: &World,
    req: &Value,
    generation: &Value,
    switch: &mut Value,
) {
    let get = json!({"action":"get","name":req["name"]});
    let view = world.post_json(VMS, &get).await.json();
    let labels = &view["machines"][0]["labels"];
    assert_eq!(&labels["aura.generation"], generation);
    let revision = labels["aura.model_revision"]
        .as_str()
        .unwrap()
        .parse::<u64>()
        .unwrap();
    assert_eq!(revision, 1);
    switch["route"]["revision"] = json!(revision);
    assert_eq!(
        world.post_json(VMS, switch).await.json(),
        json!({"ok":true,"revision":2})
    );
    let recovered = world.post_json(VMS, &get).await.json();
    let current = &recovered["machines"][0]["labels"];
    assert_eq!(&current["aura.generation"], generation);
    assert_eq!(current["aura.agent"], req["agent"]);
    assert_eq!(current["aura.plan"], "chatgpt");
}

#[tokio::test]
async fn missing_plan_does_not_consent_to_gateway_billing() {
    let (_blob, world, boxd, req) = setup().await;
    let before = boxd.calls();
    let input = json!({"action":"model","name":req["name"],"agent":req["agent"],"generation":"f".repeat(64),"route":{"kind":"select","revision":0}});
    assert_eq!(
        world.post_json(VMS, &input).await.code(),
        "INVALID_VM_REQUEST"
    );
    assert_eq!(before, boxd.calls());
}

#[tokio::test]
async fn model_refusals_identify_only_the_failed_operation_in_server_events() {
    use aura_api::cloud_hubs::BoxdError::PermissionDenied;
    for (op, operation) in [
        ("SetPlanSecret", "stage_secret"),
        ("SwitchPlan", "switch_plan"),
        ("RemovePlanSecret", "remove_old"),
        ("Exec", "node_probe"),
        ("Exec --model-only", "node_exec"),
    ] {
        let (_blob, world, boxd, req) = setup().await;
        let receipt = world.post_json(VMS, &req).await.json();
        let switch = json!({"action":"model","name":req["name"],"agent":req["agent"],
            "generation":receipt["machines"][0]["labels"]["aura.generation"],
            "route":{"kind":"select","revision":0,"plan":other_account(&req)}});
        match op.strip_prefix("Exec ") {
            Some(command) => boxd.fail_exec(command, PermissionDenied { op: "Exec" }),
            None => boxd.fail_next(op, PermissionDenied { op }),
        }
        let mut log = super::diagnostics::CaptureLog::default();
        log.operation = Some(operation);
        let _capture = log.capture();
        let denied = world.post_json(VMS, &switch).await;
        assert_eq!(denied.status, StatusCode::FORBIDDEN);
        assert_eq!(denied.code(), "VM_MODEL_DENIED");
        assert!(!denied.text.contains("operation"));
        assert!(!denied.text.contains("synthetic"));
        log.check("model", Some("model_plan"));
    }
}

/// A machine launched from an image older than model-only claims: its
/// node's CLI rejects the update. Before the probe, the selection had
/// already relabelled the machine and withdrawn its launch plan by then.
#[tokio::test]
async fn a_node_without_model_only_claims_is_refused_before_its_plan_is_touched() {
    let (_blob, world, boxd, req) = setup().await;
    let receipt = world.post_json(VMS, &req).await.json();
    let generation = &receipt["machines"][0]["labels"]["aura.generation"];
    boxd.state().old_node = true;
    let mut model = json!({"action":"model","name":req["name"],"agent":req["agent"],
        "generation":generation,"route":{"kind":"select","revision":0,
        "plan":{"provider":"claude","access_token":"synthetic-claude"}}});
    let before = boxd.calls().len();
    {
        let mut log = super::diagnostics::CaptureLog::default();
        log.operation = Some("node_probe");
        let _capture = log.capture();
        let denied = world.post_json(VMS, &model).await;
        assert_eq!(denied.status, StatusCode::FORBIDDEN);
        assert_eq!(denied.code(), "VM_MODEL_DENIED");
        assert!(denied.text.contains("too old"), "{}", denied.text);
        assert!(!denied.text.contains("synthetic"));
        log.check("model", Some("model_node"));
    }
    let made = boxd.calls()[before..].to_vec();
    assert!(
        !made
            .iter()
            .any(|call| call.contains("Plan") || call.contains("--model-only")),
        "{made:?}"
    );
    let get = json!({"action":"get","name":req["name"]});
    let labels = world.post_json(VMS, &get).await.json()["machines"][0]["labels"].clone();
    assert!(labels["aura.model_revision"].is_null(), "{labels}");
    assert_eq!(labels["aura.plan"], "chatgpt");
    // The launch's plan is still the attached one: its renewal goes through.
    model["route"] = json!({"kind":"plan","plan":req["plan"]});
    assert_eq!(
        world.post_json(VMS, &model).await.json(),
        json!({"ok":true})
    );
}

#[tokio::test]
async fn a_model_update_the_node_fails_is_logged_with_its_exit_status() {
    let (_blob, world, boxd, req) = setup().await;
    let receipt = world.post_json(VMS, &req).await.json();
    let switch = json!({"action":"model","name":req["name"],"agent":req["agent"],
        "generation":receipt["machines"][0]["labels"]["aura.generation"],
        "route":{"kind":"select","revision":0,"plan":other_account(&req)}});
    boxd.state().next_model_exit = Some(1);
    let mut log = super::diagnostics::CaptureLog::default();
    log.operation = Some("node_exit");
    log.exit_code = Some(1);
    let _capture = log.capture();
    let denied = world.post_json(VMS, &switch).await;
    assert_eq!(denied.code(), "VM_MODEL_DENIED");
    assert!(denied.text.contains("selected plan"), "{}", denied.text);
    assert!(!denied.text.contains("exit"));
    log.check("model", Some("model_plan"));
}

#[tokio::test]
async fn transient_node_probe_recovers_before_a_single_switch() {
    let (_blob, world, boxd, req) = setup().await;
    let receipt = world.post_json(VMS, &req).await.json();
    let switch = json!({"action":"model","name":req["name"],"agent":req["agent"],
        "generation":receipt["machines"][0]["labels"]["aura.generation"],
        "route":{"kind":"select","revision":0,"plan":other_account(&req)}});
    boxd.fail_next(
        "Exec",
        aura_api::cloud_hubs::BoxdError::Unavailable {
            op: "Exec",
            why: "still waking".into(),
        },
    );
    let before = boxd.calls().len();
    assert_eq!(
        world.post_json(VMS, &switch).await.json(),
        json!({"ok":true,"revision":1})
    );
    let calls = boxd.calls();
    let count = |prefix: &str| {
        calls[before..]
            .iter()
            .filter(|s| s.starts_with(prefix))
            .count()
    };
    assert_eq!(count("SwitchPlan "), 1);
    assert_eq!(count("SetPlanSecret "), 2);
    assert_eq!(count("Exec "), 3);
}
