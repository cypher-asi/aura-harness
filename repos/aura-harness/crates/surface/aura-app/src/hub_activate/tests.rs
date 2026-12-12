use std::sync::{Arc, Mutex};

use axum::http::StatusCode;
use axum::routing::{get, post};
use axum::{Json, Router};
use serde_json::{json, Value};

use super::*;
use aura_engine_cloud::hub_host::activate::{HubGrants, HubRegistration};

/// A stub of aura-api's hub routes: the user's current hub, what
/// `POST /v1/hub` answers, and the bodies posted.
#[derive(Clone)]
struct Stub {
    hub: Option<Value>,
    register: (StatusCode, Value),
    posted: Arc<Mutex<Vec<Value>>>,
}

async fn serve(stub: Stub) -> String {
    let current = stub.hub.clone();
    let posted = Arc::clone(&stub.posted);
    let grants = Arc::clone(&stub.posted);
    let app = Router::new()
        .route(
            "/v1/hub",
            get(move || {
                let hub = current.clone();
                async move {
                    match hub {
                        Some(hub) => (StatusCode::OK, Json(json!({ "hub": hub }))),
                        None => (StatusCode::NOT_FOUND, Json(json!({}))),
                    }
                }
            })
            .post(move |Json(body): Json<Value>| {
                posted.lock().expect("lock").push(body);
                let (status, answer) = stub.register.clone();
                async move { (status, Json(answer)) }
            }),
        )
        .route(
            "/v1/hub/grants",
            post(move |Json(body): Json<Value>| {
                grants.lock().expect("lock").push(body.clone());
                async move {
                    Json(json!({ "grant": {
                        "hub_id": body["hub_id"], "user": "zid-user-1", "jkt": "t",
                        "scopes": ["hub:self"], "expires_at_ms": 1,
                    }}))
                }
            }),
        );
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
        .await
        .expect("bind");
    let origin = format!("http://{}", listener.local_addr().expect("addr"));
    tokio::spawn(async move { axum::serve(listener, app).await.expect("serve") });
    origin
}

fn registration() -> HubRegistration {
    HubRegistration {
        machine: "aura-hub-inst1".into(),
        region: String::new(),
        domain: "aura-hub-inst1.boxd.sh".into(),
    }
}

fn stub(hub: Option<Value>, register: (StatusCode, Value)) -> Stub {
    Stub {
        hub,
        register,
        posted: Arc::new(Mutex::new(Vec::new())),
    }
}

#[tokio::test]
async fn the_hubs_row_naming_the_machine_is_kept() {
    let hub = json!({ "hub_id": "h1", "state": "active", "machine": "aura-hub-inst1" });
    let stub = stub(Some(hub), (StatusCode::OK, json!({})));
    let posted = Arc::clone(&stub.posted);
    let grants = DeviceGrants::new(&serve(stub).await, "zid").expect("client");
    assert_eq!(grants.hub_id(&registration()).await.expect("id"), "h1");
    assert!(posted.lock().expect("lock").is_empty());
}

#[tokio::test]
async fn a_cloud_hub_is_registered_activating_without_an_empty_region() {
    let answer = json!({ "hub": { "hub_id": "h2", "state": "activating" } });
    let stub = stub(None, (StatusCode::OK, answer));
    let posted = Arc::clone(&stub.posted);
    let grants = DeviceGrants::new(&serve(stub).await, "zid").expect("client");
    assert_eq!(grants.hub_id(&registration()).await.expect("id"), "h2");
    let body = posted.lock().expect("lock")[0].clone();
    assert_eq!(body["kind"], "cloud");
    assert_eq!(body["state"], "activating");
    assert_eq!(body["machine"], "aura-hub-inst1");
    assert_eq!(body["domain"], "aura-hub-inst1.boxd.sh");
    assert!(body.get("region").is_none(), "{body}");
}

#[tokio::test]
async fn a_hub_taken_says_what_to_do() {
    let taken = json!({ "error": { "code": "HUB_TAKEN", "message": "taken" } });
    let other = json!({ "hub_id": "h0", "state": "active", "machine": "laptop" });
    let grants = DeviceGrants::new(
        &serve(stub(Some(other), (StatusCode::CONFLICT, taken))).await,
        "zid",
    )
    .expect("client");
    let err = grants.hub_id(&registration()).await.expect_err("taken");
    assert!(err.contains("Another live hub holds your account"), "{err}");
}

#[tokio::test]
async fn the_hubs_own_key_is_granted_and_aura_apis_origin_kept() {
    let stub = stub(None, (StatusCode::OK, json!({})));
    let posted = Arc::clone(&stub.posted);
    let origin = serve(stub).await;
    let grants = DeviceGrants::new(&format!("{origin}/"), "zid").expect("client");
    let key = r#"{"jwk":{"kty":"OKP","crv":"Ed25519","x":"abc"},"jkt":"t"}"#;
    let grant = grants.grant("h1", key).await.expect("granted");
    assert_eq!(grant.user, "zid-user-1");
    assert_eq!(grant.api, origin);
    assert_eq!(posted.lock().expect("lock")[0]["public_key"]["x"], "abc");
    assert!(grants.grant("h1", "not json").await.is_err());
}

#[test]
fn the_hub_key_reads_whole_or_as_its_jwk() {
    let jwk = r#"{"kty":"OKP","crv":"Ed25519","x":"abc"}"#;
    let whole = format!(r#"{{"jwk":{jwk},"jkt":"t"}}"#);
    assert_eq!(parse_hub_key(jwk).expect("jwk").x, "abc");
    assert_eq!(parse_hub_key(&whole).expect("whole").x, "abc");
    assert!(parse_hub_key(r#"{"jwk":1}"#).is_err());
}

#[test]
fn the_install_and_adopted_build_are_read_from_the_cloud_folder() {
    let dir = tempfile::tempdir().expect("tempdir");
    assert_eq!(saved_install(dir.path()), None);
    assert!(matches!(
        adopted_build(dir.path()),
        Err(ActivateError::NoBuild { .. })
    ));
    std::fs::write(dir.path().join("placements.json"), r#"{"install":"ab12"}"#).expect("write");
    assert_eq!(saved_install(dir.path()).as_deref(), Some("ab12"));
    let sidecar = sidecar_path(&cloud_binary_path(dir.path()));
    std::fs::create_dir_all(sidecar.parent().expect("bin")).expect("mkdir");
    std::fs::write(&sidecar, "{").expect("write");
    let err = adopted_build(dir.path()).expect_err("unreadable");
    assert!(err.to_string().contains("never uploaded"), "{err}");
    let cached = json!({ "build": "0123456789abcdef", "commit": "c", "sha256": "s",
                         "runner": "aura-builds-x", "capability": "cap", "source": "provider" });
    std::fs::write(&sidecar, cached.to_string()).expect("write");
    assert_eq!(
        adopted_build(dir.path()).expect("build").runner,
        "aura-builds-x"
    );
    assert_eq!(hub_plan("ab12").machine, "aura-hub-ab12");
    assert_eq!(hub_plan("ab12").size, HUB_SIZE);
}

/// A user who confirms whatever the review names.
struct Yes;

#[async_trait::async_trait]
impl ConfirmExposure for Yes {
    async fn confirm(&self, _: &Exposure) -> Result<(), String> {
        Ok(())
    }
}

#[tokio::test]
async fn nothing_runs_without_a_key_an_install_or_a_build() {
    let dir = tempfile::tempdir().expect("tempdir");
    let quiet = |_| {};
    let none = CloudConfig::defaults();
    let err = activate_with(&none, "zid", dir.path(), KeySource::Device, &Yes, &quiet).await;
    assert!(matches!(err, Err(ActivateError::NoBoxdKey)));
    let config = with_key(&none, &BoxdApiKey::new("bxd_device"));
    let err = activate_with(&config, "zid", dir.path(), KeySource::Device, &Yes, &quiet).await;
    assert!(matches!(err, Err(ActivateError::NoInstall(_))));
    std::fs::write(dir.path().join("placements.json"), r#"{"install":"ab12"}"#).expect("write");
    let err = activate_with(&config, "zid", dir.path(), KeySource::Device, &Yes, &quiet).await;
    assert!(matches!(err, Err(ActivateError::NoBuild { .. })));
}

#[test]
fn the_report_says_what_the_hub_holds() {
    let done = Activated {
        machine: "aura-hub-ab12".into(),
        created: false,
        build_installed: true,
        key: KeyHandedOver::Minted {
            id: "k2".into(),
            name: "aura-hub-ab12".into(),
            replaced: 1,
        },
        hub_id: "h1".into(),
        user: "u".into(),
        warnings: vec!["boxd key k0 wasn't deleted".into()],
    };
    let said = describe(&done);
    assert!(said.contains("aura-hub-ab12 (already there)"), "{said}");
    assert!(said.contains("1 earlier one(s) deleted"), "{said}");
    assert!(said.contains("Note: boxd key k0"), "{said}");
}
