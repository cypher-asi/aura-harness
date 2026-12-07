use super::*;
use crate::tests::{cmd, instance};
use aura_client::Action;

/// The URL must name a disposable database dedicated to this test.
#[tokio::test]
#[ignore = "requires a disposable PostgreSQL database"]
#[allow(clippy::too_many_lines)] // One sign-in and retry across two native clients and a real tenant database.
async fn remote_login_opens_existing_tenant_and_preserves_retries() {
    let url = std::env::var("AURA_ACCOUNT_TEST_DATABASE_URL").unwrap();
    let pool = aura_db::connect(&aura_db::DbConfig::new(
        aura_db::DatabaseUrl::parse(&url).unwrap(),
    ))
    .await
    .unwrap();
    aura_db::migrate(&pool).await.unwrap();
    let tenant = aura_db::ensure_personal_org(&pool, "account-a")
        .await
        .unwrap();
    aura_db::ensure_personal_org(&pool, "account-b")
        .await
        .unwrap();
    let dir = tempfile::tempdir().unwrap();
    let (hub, _, _, server) = instance(&dir).await;
    let save = cmd(Action::SaveDraft {
        text: "Existing workspace".into(),
        version: 0,
        uploads: vec![],
    });
    hub.command("desktop", &save).await.unwrap();
    let (identity_origin, identity_task) = identity_service().await;
    let client = ZosClient::at_origin(&identity_origin).unwrap();
    assert!(client.login("mobile@example.test", "bad").await.is_err());
    let phone = client
        .login("mobile@example.test", "fixture")
        .await
        .unwrap();
    assert_eq!(phone.user_id, "account-a");
    let directory = router(Arc::new(Accounts {
        identity: Box::new(client),
        database: pool,
        hubs: BTreeMap::from([(tenant.org_id, hub)]),
    }));
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let mobile = Endpoint::new(&format!("http://{}", listener.local_addr().unwrap())).unwrap();
    let task = tokio::spawn(async move { axum::serve(listener, directory).await.unwrap() });
    for (token, status) in [
        ("other", StatusCode::FORBIDDEN),
        ("invalid", StatusCode::UNAUTHORIZED),
    ] {
        let err = mobile.snapshot(token, None).await.unwrap_err();
        assert_eq!(
            err.downcast_ref::<reqwest::Error>().unwrap().status(),
            Some(status)
        );
    }
    mobile.command(&phone.access_token, &save).await.unwrap();
    let account = mobile
        .snapshot(&phone.access_token, None)
        .await
        .unwrap()
        .unwrap()
        .account;
    assert_eq!(account.agents["alpha"].draft.text, "Existing workspace");
    assert_eq!(account.agents["alpha"].draft.version, 1);
    task.abort();
    server.abort();
    identity_task.abort();
}

async fn identity_service() -> (String, tokio::task::JoinHandle<()>) {
    use serde_json::{json, Value};
    async fn login(Json(credentials): Json<Value>) -> Result<Json<Value>, StatusCode> {
        if credentials["email"] != "mobile@example.test" || credentials["password"] != "fixture" {
            return Err(StatusCode::UNAUTHORIZED);
        }
        Ok(Json(json!({"accessToken":"phone"})))
    }
    async fn profile(headers: HeaderMap) -> Result<Json<Value>, StatusCode> {
        let id = match bearer(&headers)? {
            "phone" => "account-a",
            "other" => "account-b",
            _ => return Err(StatusCode::UNAUTHORIZED),
        };
        Ok(Json(json!({"id":id})))
    }
    let api = Router::new()
        .route("/api/v2/accounts/login", post(login))
        .route("/api/users/current", get(profile));
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let origin = format!("http://{}", listener.local_addr().unwrap());
    let task = tokio::spawn(async move { axum::serve(listener, api).await.unwrap() });
    (origin, task)
}
