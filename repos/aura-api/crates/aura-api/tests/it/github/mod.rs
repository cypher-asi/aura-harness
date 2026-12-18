//! `/v1/github/*`: connecting a GitHub account through the browser,
//! minting one-repository tokens checked live, and protecting a branch,
//! against a fake GitHub and in-memory stores.

mod hub;
mod managed_runner;
mod protect;
mod token;

use crate::support::{
    app_with_pool, token_for, FakeAccounts, HubParts, StubZauth, HUB_ORIGIN, USER,
};
use aura_api::github::fake::FakeGithub;
use aura_api::github::GithubService;
use axum::body::Body;
use axum::http::{header, HeaderMap, Request, StatusCode};
use axum::Router;
use serde_json::{json, Value};
use std::sync::Arc;
use tower::ServiceExt;

/// The App's OAuth client secret, which keys the signed state.
pub const SECRET: &str = "gh-client-hush";
/// The App's id.
pub const APP_ID: u64 = 4242;
/// Every permission the App asks for, granted.
pub const ALL: &[(&str, &str)] = &[
    ("contents", "write"),
    ("pull_requests", "write"),
    ("workflows", "write"),
    ("statuses", "write"),
    ("administration", "write"),
    ("metadata", "read"),
];

/// The GitHub App over `fake`.
pub fn service(fake: &FakeGithub) -> Arc<GithubService> {
    Arc::new(GithubService::new(
        Arc::new(fake.clone()),
        APP_ID,
        "Iv1.client",
        SECRET,
        HUB_ORIGIN,
    ))
}

/// An answer: status, headers and body text.
pub struct Answer {
    pub status: StatusCode,
    pub headers: HeaderMap,
    pub text: String,
}

impl Answer {
    pub fn json(&self) -> Value {
        serde_json::from_str(&self.text).unwrap_or(Value::Null)
    }

    pub fn code(&self) -> Value {
        self.json()["error"]["code"].clone()
    }
}

/// The app with a GitHub App over a fake GitHub (or none).
pub struct World {
    pub app: Router,
    pub fake: FakeGithub,
    pub zid: String,
    /// The accounts the app signs users in with.
    pub accounts: Arc<FakeAccounts>,
    _zauth: StubZauth,
}

impl World {
    pub async fn new(configured: bool) -> Self {
        Self::with_cloud(configured, None, None, None).await
    }

    async fn with_cloud(
        configured: bool,
        cloud: Option<Arc<aura_api::cloud_hubs::CloudHubs>>,
        pool: Option<aura_db::PgPool>,
        uploads: Option<Arc<aura_api::blob::BlobStore>>,
    ) -> Self {
        let zauth = StubZauth::start().await;
        let fake = FakeGithub::default();
        let parts = HubParts {
            grants: Arc::default(),
            signs: true,
            origin: None,
            cloud,
            github: configured.then(|| service(&fake)),
        };
        let accounts = Arc::new(FakeAccounts::default());
        if let Some(db) = &pool {
            let tenant = aura_db::ensure_personal_org(db, USER).await.unwrap();
            accounts.tenants.lock().unwrap().insert(USER.into(), tenant);
        }
        let app = app_with_pool(
            zauth.identity(),
            accounts.clone(),
            uploads,
            aura_api::uploads::FILE_LIMIT,
            &parts,
            None,
            pool,
        );
        Self {
            app,
            fake,
            zid: token_for(USER, "s1", 0),
            accounts,
            _zauth: zauth,
        }
    }

    /// The user's tenant, made as a sign-in makes it if there is none yet.
    pub fn tenant(&self) -> aura_db::Tenant {
        *self
            .accounts
            .tenants
            .lock()
            .unwrap()
            .entry(USER.into())
            .or_insert(aura_db::Tenant {
                org_id: aura_db::Uuid::now_v7(),
                user_id: aura_db::Uuid::now_v7(),
            })
    }

    /// `method uri` with the user's bearer token (when `signed_in`), a
    /// body of `content_type`.
    pub async fn send(
        &self,
        method: &str,
        uri: &str,
        signed_in: bool,
        body: Option<(&str, String)>,
    ) -> Answer {
        let mut request = Request::builder().method(method).uri(uri);
        if signed_in {
            request = request.header(header::AUTHORIZATION, format!("Bearer {}", self.zid));
        }
        let body = match body {
            Some((content_type, body)) => {
                request = request.header(header::CONTENT_TYPE, content_type);
                Body::from(body)
            }
            None => Body::empty(),
        };
        let response = self
            .app
            .clone()
            .oneshot(request.body(body).unwrap())
            .await
            .unwrap();
        let (parts, body) = response.into_parts();
        let bytes = axum::body::to_bytes(body, 1 << 20).await.unwrap();
        Answer {
            status: parts.status,
            headers: parts.headers,
            text: String::from_utf8_lossy(&bytes).into_owned(),
        }
    }

    pub async fn post_json(&self, uri: &str, body: &Value) -> Answer {
        let body = Some(("application/json", body.to_string()));
        self.send("POST", uri, true, body).await
    }

    /// The signed `state` of a new connect.
    pub async fn state(&self) -> String {
        let answer = self.send("POST", "/v1/github/connect", true, None).await;
        assert_eq!(answer.status, StatusCode::OK, "{}", answer.text);
        let url = reqwest::Url::parse(answer.json()["install_url"].as_str().unwrap()).unwrap();
        let state = url.query_pairs().find(|(name, _)| name == "state").unwrap();
        state.1.into_owned()
    }

    /// GitHub's redirect back with `query`.
    pub async fn callback(&self, query: &[(&str, &str)]) -> Answer {
        let uri = aura_api::github::with_query("/v1/github/callback", query);
        self.send("GET", &uri, false, None).await
    }

    /// Post the confirm page's form with `pending`.
    pub async fn confirm(&self, pending: &str) -> Answer {
        let body = format!("pending={}", aura_api::github::encode(pending));
        let form = Some(("application/x-www-form-urlencoded", body));
        self.send("POST", "/v1/github/confirm", false, form).await
    }

    /// GitHub user 7 (`octo`), signing in with code `c1`, sees
    /// installation 5 on `acme` granted `permissions`, which reaches
    /// `acme/app`, where octo has `role`.
    pub fn github_user(&self, permissions: &[(&str, &str)], role: &str) {
        self.fake.add_user("c1", 7, "octo", &[5]);
        self.fake
            .install(5, "acme", permissions, &[(11, "acme/app")]);
        self.fake.set_role("acme/app", "octo", 7, role);
    }

    /// Link octo (see [`Self::github_user`]) through the browser.
    pub async fn linked(&self, permissions: &[(&str, &str)], role: &str) {
        self.github_user(permissions, role);
        let state = self.state().await;
        let page = self
            .callback(&[("code", "c1"), ("state", &state), ("installation_id", "5")])
            .await;
        assert_eq!(page.status, StatusCode::OK, "{}", page.text);
        let done = self.confirm(&pending_of(&page.text)).await;
        assert_eq!(done.status, StatusCode::OK, "{}", done.text);
    }

    pub async fn connections(&self) -> Value {
        let answer = self.send("GET", "/v1/github/connections", true, None).await;
        assert_eq!(answer.status, StatusCode::OK, "{}", answer.text);
        assert_eq!(answer.headers[header::CACHE_CONTROL], "no-store");
        answer.json()
    }
}

/// The hidden `pending` field of a confirm page.
pub fn pending_of(html: &str) -> String {
    let start = html.find("name=\"pending\" value=\"").unwrap() + 22;
    let end = html[start..].find('"').unwrap();
    html[start..start + end].to_string()
}

fn assert_page_headers(headers: &HeaderMap) {
    assert!(headers[header::CONTENT_TYPE]
        .to_str()
        .unwrap()
        .starts_with("text/html"));
    assert_eq!(headers[header::CACHE_CONTROL], "no-store");
    assert_eq!(
        headers[header::CONTENT_SECURITY_POLICY],
        "default-src 'none'; style-src 'unsafe-inline'; form-action 'self'"
    );
    assert_eq!(headers[header::X_FRAME_OPTIONS], "DENY");
}

#[tokio::test]
async fn the_connect_links_name_the_app_the_client_and_the_callback() {
    let world = World::new(true).await;
    let start = world.send("POST", "/v1/github/connect", true, None).await;
    assert_eq!(start.headers[header::CACHE_CONTROL], "no-store");
    let start = start.json();
    let install = start["install_url"].as_str().unwrap();
    assert!(
        install.starts_with("https://github.com/apps/aura-test/installations/new?state="),
        "{install}"
    );
    let authorize = start["authorize_url"].as_str().unwrap();
    assert!(
        authorize
            .starts_with("https://github.com/login/oauth/authorize?client_id=Iv1.client&state="),
        "{authorize}"
    );
    assert!(
        authorize.ends_with("&redirect_uri=https%3A%2F%2Fapi.aura.test%2Fv1%2Fgithub%2Fcallback"),
        "{authorize}"
    );
    assert!(start["expires_at_ms"].as_i64().unwrap() > 0);
    let app = world
        .send("GET", "/v1/github/app", false, None)
        .await
        .json();
    assert_eq!(
        app,
        json!({ "slug": "aura-test", "bot_id": 99, "app_id": APP_ID })
    );
}

#[tokio::test]
async fn connect_callback_confirm_then_connections_show_the_link() {
    let world = World::new(true).await;
    world.github_user(ALL, "write");
    assert_eq!(world.connections().await["account"], Value::Null);

    let state = world.state().await;
    let page = world
        .callback(&[
            ("code", "c1"),
            ("state", &state),
            ("installation_id", "5"),
            ("setup_action", "install"),
        ])
        .await;
    assert_eq!(page.status, StatusCode::OK, "{}", page.text);
    assert_page_headers(&page.headers);
    assert!(
        page.text
            .contains(&format!("Connect GitHub @octo to Aura account {USER}?")),
        "{}",
        page.text
    );
    assert!(page
        .text
        .contains("Aura can push to these repositories while you can"));
    assert!(page.text.contains("acme/app (write)"));
    assert!(page.text.contains("action=\"/v1/github/confirm\""));
    assert_eq!(
        world.connections().await["account"],
        Value::Null,
        "not before confirming"
    );

    let done = world.confirm(&pending_of(&page.text)).await;
    assert_eq!(done.status, StatusCode::OK, "{}", done.text);
    assert_page_headers(&done.headers);
    assert!(done.text.contains("Connected") && done.text.contains("Go back to Aura"));

    let connections = world.connections().await;
    assert_eq!(connections["app"]["slug"], "aura-test");
    assert_eq!(connections["app"]["app_id"], APP_ID);
    assert_eq!(connections["account"]["id"], 7);
    assert_eq!(connections["account"]["login"], "octo");
    assert_eq!(
        connections["repos"],
        json!([{ "full_name": "acme/app", "id": 11, "installation_id": 5, "permission": "write" }])
    );

    let gone = world
        .send("DELETE", "/v1/github/connections", true, None)
        .await;
    assert_eq!(gone.status, StatusCode::NO_CONTENT);
    let connections = world.connections().await;
    assert_eq!(connections["account"], Value::Null);
    assert_eq!(connections["repos"], json!([]));
}

#[tokio::test]
async fn a_bad_or_expired_state_or_pending_is_refused() {
    let world = World::new(true).await;
    world.github_user(ALL, "write");
    for state in ["", "garbage", "abc.def"] {
        let page = world.callback(&[("code", "c1"), ("state", state)]).await;
        assert_eq!(page.status, StatusCode::BAD_REQUEST, "{state}");
        assert_page_headers(&page.headers);
        assert!(page.text.contains("not valid"), "{}", page.text);
    }
    let sealer = aura_api::github::Sealer::new(SECRET.as_bytes());
    let old = json!({
        "user_id": "0190a5a0-0000-7000-8000-000000000001",
        "org_id": "0190a5a0-0000-7000-8000-000000000002",
        "zos_user_id": USER, "exp": 1, "nonce": "n",
    });
    let expired = sealer.seal(aura_api::github::STATE_KIND, &old).unwrap();
    let page = world.callback(&[("code", "c1"), ("state", &expired)]).await;
    assert_eq!(page.status, StatusCode::BAD_REQUEST);
    assert!(page.text.contains("expired"), "{}", page.text);

    let forged = aura_api::github::Sealer::new(b"another secret")
        .seal(aura_api::github::STATE_KIND, &json!({ "exp": u64::MAX }))
        .unwrap();
    let page = world.callback(&[("code", "c1"), ("state", &forged)]).await;
    assert_eq!(page.status, StatusCode::BAD_REQUEST);

    let state = world.state().await;
    assert_eq!(
        world.confirm(&state).await.status,
        StatusCode::BAD_REQUEST,
        "a state is no pending"
    );
    assert_eq!(
        world.confirm("garbage").await.status,
        StatusCode::BAD_REQUEST
    );
    let page = world.callback(&[("code", "c1"), ("state", &state)]).await;
    let pending = pending_of(&page.text);
    let page = world.callback(&[("code", "c1"), ("state", &pending)]).await;
    assert_eq!(
        page.status,
        StatusCode::BAD_REQUEST,
        "a pending is no state"
    );
    assert_eq!(world.connections().await["account"], Value::Null);
}

#[tokio::test]
async fn an_install_waiting_for_approval_says_so() {
    let world = World::new(true).await;
    let state = world.state().await;
    let page = world
        .callback(&[("state", &state), ("setup_action", "request")])
        .await;
    assert_eq!(page.status, StatusCode::OK);
    assert!(
        page.text.contains("sent to the owner for approval"),
        "{}",
        page.text
    );
    assert!(page.text.contains("/github connect"));
    let page = world.callback(&[("state", &state)]).await;
    assert_eq!(page.status, StatusCode::BAD_REQUEST);
}

#[tokio::test]
async fn an_installation_the_user_cant_see_is_refused() {
    let world = World::new(true).await;
    world.github_user(ALL, "write");
    world.fake.install(9, "evil", ALL, &[(99, "evil/repo")]);
    let state = world.state().await;
    let page = world
        .callback(&[("code", "c1"), ("state", &state), ("installation_id", "9")])
        .await;
    assert_eq!(page.status, StatusCode::FORBIDDEN, "{}", page.text);
    assert!(!page.text.contains("name=\"pending\""));
    assert_eq!(world.connections().await["account"], Value::Null);
}

#[tokio::test]
async fn html_in_github_names_is_escaped() {
    let world = World::new(true).await;
    world.fake.add_user("c1", 7, "octo", &[5]);
    world.fake.install(5, "acme", ALL, &[(11, "acme/<script>")]);
    let state = world.state().await;
    let page = world.callback(&[("code", "c1"), ("state", &state)]).await;
    assert_eq!(page.status, StatusCode::OK);
    assert!(!page.text.contains("<script>"));
    assert!(page.text.contains("acme/&lt;script&gt;"));
}

#[tokio::test]
async fn without_the_app_every_route_is_503() {
    let world = World::new(false).await;
    for (method, uri) in [
        ("GET", "/v1/github/app"),
        ("POST", "/v1/github/connect"),
        ("GET", "/v1/github/connections"),
        ("DELETE", "/v1/github/connections"),
    ] {
        let answer = world.send(method, uri, true, None).await;
        assert_eq!(
            answer.status,
            StatusCode::SERVICE_UNAVAILABLE,
            "{method} {uri}"
        );
        assert_eq!(answer.code(), "GITHUB_UNAVAILABLE", "{method} {uri}");
    }
    for uri in ["/v1/github/token", "/v1/github/protect"] {
        let answer = world
            .post_json(
                uri,
                &json!({ "repo": "o/r", "branch": "main", "access": "member" }),
            )
            .await;
        assert_eq!(answer.status, StatusCode::SERVICE_UNAVAILABLE, "{uri}");
        assert_eq!(answer.code(), "GITHUB_UNAVAILABLE");
    }
    let page = world.callback(&[("code", "c"), ("state", "s")]).await;
    assert_eq!(page.status, StatusCode::SERVICE_UNAVAILABLE);
    assert_page_headers(&page.headers);
    let answer = world.send("POST", "/v1/github/connect", false, None).await;
    assert_eq!(answer.status, StatusCode::UNAUTHORIZED, "sign-in first");
}
