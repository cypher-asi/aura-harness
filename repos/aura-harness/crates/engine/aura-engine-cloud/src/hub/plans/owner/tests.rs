use super::*;
use crate::fake::FakeProvider;
use crate::plans::{PlanSync, UNLINKED};
use crate::CloudError;
use aura_auth::{Vault, ZidIdentity};
use aura_core_auth::{
    AuthError, AuthorizationRequest, CallbackParams, LinkGrant, LinkStatus, OAuthTokens,
    RedirectStrategy, SubscriptionProvider,
};
use chrono::Duration;

const KIND: ProviderKind = ProviderKind::Chatgpt;
struct Subscription;

fn tokens(access: &str, seconds: i64) -> OAuthTokens {
    OAuthTokens {
        access_token: access.into(),
        refresh_token: Some("rotating".into()),
        id_token: None,
        scope: String::new(),
        expires_at: Utc::now() + Duration::seconds(seconds),
        issued_at: None,
    }
}

#[async_trait]
impl SubscriptionProvider for Subscription {
    fn kind(&self) -> ProviderKind {
        KIND
    }
    fn redirect(&self) -> RedirectStrategy {
        unreachable!()
    }
    fn client_id(&self, _: Option<&str>) -> String {
        unreachable!()
    }
    fn authorization_url(&self, _: &AuthorizationRequest) -> Result<String, AuthError> {
        unreachable!()
    }
    async fn exchange(
        &self,
        _: &AuthorizationRequest,
        _: &CallbackParams,
    ) -> Result<LinkGrant, AuthError> {
        unreachable!()
    }
    async fn refresh(&self, _: &LinkedAccount, old: &OAuthTokens) -> Result<LinkGrant, AuthError> {
        let seconds = match old.access_token.as_str() {
            "revoked" => return Err(AuthError::ReauthRequired("refused".into())),
            "offline" => return Err(AuthError::Unavailable("offline".into())),
            "bad-expiry" => -60,
            "old" => 3600,
            _ => panic!("unexpected refresh"),
        };
        Ok(LinkGrant {
            tokens: tokens("new", seconds),
            subject: None,
            label: None,
            client_id: "client".into(),
            plan_enabled: true,
        })
    }
    fn credential(&self, tokens: &OAuthTokens) -> InferenceCredential {
        InferenceCredential {
            provider: KIND,
            bearer: tokens.access_token.clone(),
            headers: Vec::new(),
            system_preamble: None,
        }
    }
}

fn manager(dir: &tempfile::TempDir) -> Arc<AuthManager> {
    Arc::new(
        AuthManager::with_identity(
            Vault::files_at(dir.path()),
            Arc::new(ZidIdentity::new().unwrap()),
        )
        .with_subscription(Arc::new(Subscription)),
    )
}

fn alice() -> Owner {
    Owner::Zid {
        user_id: "alice".into(),
    }
}

fn put(auth: &AuthManager, owner: Owner, id: &str, tokens: &OAuthTokens) {
    let link = LinkedAccount {
        id: id.into(),
        provider: KIND,
        owner,
        subject: format!("account-{id}"),
        label: id.into(),
        client_id: "client".into(),
        plan_enabled: true,
        expires_at: tokens.expires_at,
        created_at: Utc::now(),
        status: LinkStatus::Active,
        plan: None,
        token_tail: None,
    };
    auth.vault().put_link(&link, tokens).unwrap();
}

const MODEL: &str = "chatgpt/gpt-6.3-astra";

/// The grant a machine for member `m1` asks of plan `kind`.
fn ask(kind: ProviderKind) -> crate::managed::plan_account::PlanAsk<'static> {
    crate::managed::plan_account::PlanAsk {
        kind,
        model: MODEL,
        member: "m1",
    }
}

/// Sign `auth` in to ZID as alice.
fn sign_in(auth: &AuthManager) {
    auth.vault()
        .save_zid_session(&aura_core_auth::ZidSession {
            access_token: "desktop-only".into(),
            refresh_token: "never-send".into(),
            session_id: "session".into(),
            machine_id: "desktop".into(),
            identity_id: "alice".into(),
            email: "alice@example.invalid".into(),
            expires_at: Utc::now() + Duration::hours(1),
            created_at: Utc::now(),
        })
        .unwrap();
}

/// The name of alice's account machine.
fn alices_machine() -> String {
    let hash = blake3::hash(b"aura-owner:zid:alice").to_hex();
    format!("aura-vm-{}", &hash[..32])
}

#[tokio::test]
async fn managed_plan_uses_only_the_selected_owners_refreshed_access_and_account() {
    use serde_json::json;

    let dir = tempfile::tempdir().unwrap();
    let auth = manager(&dir);
    let provider = crate::managed::ManagedProvider::new(auth.clone()).unwrap();
    let name = alices_machine();
    put(&auth, alice(), "a", &tokens("old", -60));
    assert!(provider.plan(&name, ask(KIND)).await.is_err());
    sign_in(&auth);
    assert!(provider.plan("aura-vm-foreign", ask(KIND)).await.is_err());
    assert!(provider
        .plan(&name, ask(ProviderKind::Claude))
        .await
        .is_err());
    let grant = provider.plan(&name, ask(KIND)).await.unwrap();
    assert_eq!(
        grant,
        json!({"provider":"chatgpt","access_token":"new","account_id":"account-a"})
    );
}

/// What this computer's own model calls know of the accounts' limits.
#[derive(Default)]
struct Known {
    /// When each limited account is back, in Unix seconds
    limits: parking_lot::Mutex<std::collections::HashMap<String, u64>>,
}

impl Known {
    fn limit(&self, account: &str, secs_from_now: u64) {
        let until = aura_core_types::time::now_ms() / 1000 + secs_from_now;
        self.limits.lock().insert(account.into(), until);
    }
}

impl crate::plans::PlanChoice for Known {
    fn rank(&self, mut accounts: Vec<PlanAccount>, _model: &str) -> Vec<PlanAccount> {
        let limits = self.limits.lock();
        accounts.sort_by_key(|account| limits.get(&account.id).copied().unwrap_or(0));
        accounts
    }

    fn limited_until(&self, account: &str, _model: &str) -> Option<u64> {
        self.limits.lock().get(account).copied()
    }

    fn limited(&self, account: &str, until: u64) {
        self.limits.lock().insert(account.into(), until);
    }
}

#[tokio::test]
async fn a_managed_machine_gets_the_account_with_room_not_the_first_linked() {
    let dir = tempfile::tempdir().unwrap();
    let auth = manager(&dir);
    sign_in(&auth);
    put(&auth, alice(), "a", &tokens("first", 3600));
    put(&auth, alice(), "b", &tokens("second", 3600));
    let provider = crate::managed::ManagedProvider::new(auth).unwrap();
    let name = alices_machine();
    let granted = |grant: serde_json::Value| {
        let account = grant["account_id"].as_str().unwrap().to_owned();
        (grant["access_token"].as_str().unwrap().to_owned(), account)
    };

    // Nothing known of the accounts: link order, as before.
    let grant = provider.plan(&name, ask(KIND)).await.unwrap();
    assert_eq!(granted(grant), ("first".into(), "account-a".into()));

    // The first ran out here, as the vault's first Claude account did
    // while a second, linked after, had room.
    let known = Arc::new(Known::default());
    provider.set_plan_choice(known.clone());
    known.limit("a", 36 * 3600);
    let grant = provider.plan(&name, ask(KIND)).await.unwrap();
    assert_eq!(granted(grant), ("second".into(), "account-b".into()));

    // The model then refused the machine on the second too: it is passed
    // over, and with every account out nothing is granted.
    let api: &dyn crate::provider::ManagedBootstrap = &provider;
    api.model_limited("m1");
    assert!(known.limits.lock().contains_key("b"));
    let refused = provider.plan(&name, ask(KIND)).await.unwrap_err();
    assert!(matches!(refused, CloudError::PlanLimit(_)), "{refused:?}");
    let text = refused.to_string();
    assert!(
        text.starts_with("ChatGPT plan limit reached on every linked account; it resets in "),
        "{text}"
    );
    // A refusal hands no account: a limit met later is not laid on one.
    known.limits.lock().clear();
    api.model_limited("m1");
    assert!(known.limits.lock().is_empty());
}

/// What a fleet API was asked, as `path action`.
type Asked = Arc<parking_lot::Mutex<Vec<String>>>;

/// A fleet API with no launch protocol, so its client takes the old path,
/// which pins a release (`slot`) before it asks for a machine. Every
/// other request is refused. Its origin, what it was asked and its task.
async fn fleet_api(slot: String) -> (String, Asked, tokio::task::JoinHandle<()>) {
    use axum::extract::Request;
    use axum::http::StatusCode;

    let asked = Asked::default();
    let seen = asked.clone();
    let app = axum::Router::new().fallback(move |request: Request| {
        let (seen, slot) = (seen.clone(), slot.clone());
        async move {
            let path = request.uri().path().to_owned();
            let body = axum::body::to_bytes(request.into_body(), 1 << 20).await;
            let body: serde_json::Value = body
                .ok()
                .and_then(|bytes| serde_json::from_slice(&bytes).ok())
                .unwrap_or_default();
            let action = body["action"].as_str().unwrap_or("-").to_owned();
            seen.lock().push(format!("{path} {action}"));
            if action == "select" {
                let pin = serde_json::json!({"name":slot,"build":"0123456789abcdef",
                    "commit":"b".repeat(40),"sha256":"a".repeat(64)});
                return (StatusCode::OK, axum::Json(pin));
            }
            (StatusCode::NOT_FOUND, axum::Json(serde_json::Value::Null))
        }
    });
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let origin = format!("http://{}", listener.local_addr().unwrap());
    let server = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    (origin, asked, server)
}

#[tokio::test]
async fn with_every_account_out_no_machine_is_asked_of_the_fleet() {
    let name = alices_machine();
    let (origin, asked, server) = fleet_api(format!("{name}-1")).await;
    let dir = tempfile::tempdir().unwrap();
    let auth = manager(&dir);
    sign_in(&auth);
    put(&auth, alice(), "a", &tokens("first", 3600));
    let provider = crate::managed::ManagedProvider::at(auth, &origin).unwrap();
    let known = Arc::new(Known::default());
    provider.set_plan_choice(known.clone());
    known.limit("a", 2 * 3600 + 30 * 60);

    let api: &dyn crate::provider::ManagedBootstrap = &provider;
    let refused = api
        .bootstrap(&name, "m1", "owner", "install", Some(MODEL))
        .await
        .err()
        .expect("no account has room");
    // One account: no word of others, and the reset a hold can read.
    let text = refused.to_string();
    assert!(
        text.starts_with("ChatGPT plan limit reached; it resets in 2h "),
        "{text}"
    );
    let asked = asked.lock().clone();
    assert!(
        asked.iter().any(|ask| ask.ends_with(" select")),
        "{asked:?}"
    );
    assert!(
        !asked
            .iter()
            .any(|ask| ask.ends_with(" bootstrap") || ask.contains("/launches ")),
        "{asked:?}"
    );
    server.abort();
}

#[tokio::test]
async fn expired_plan_rotates_once_without_desktop_and_survives_restart() {
    let dir = tempfile::tempdir().unwrap();
    let auth = manager(&dir);
    assert_eq!(auth.owner(), Owner::Local);
    put(&auth, alice(), "a", &tokens("old", -60));
    let plans = VaultPlans::for_owner(auth, alice());
    let owner = alice();
    let (a, b) = tokio::join!(
        plans.credential(&owner, KIND, 900),
        plans.account_credential(&owner, KIND, "a", 900)
    );
    for result in [a, b] {
        assert_eq!(result.unwrap().unwrap().bearer, "new");
    }
    drop(plans);
    let reopened = VaultPlans::for_owner(manager(&dir), alice());
    assert_eq!(
        reopened
            .credential(&owner, KIND, 900)
            .await
            .unwrap()
            .unwrap()
            .bearer,
        "new"
    );
}

#[tokio::test]
async fn revocation_or_expired_refresh_clears_published_secret_on_same_tick() {
    for reason in ["revoked", "offline", "bad-expiry"] {
        let dir = tempfile::tempdir().unwrap();
        let auth = manager(&dir);
        put(&auth, alice(), "a", &tokens("valid", 3600));
        let fake = FakeProvider::new();
        let sync = PlanSync::new(
            Arc::new(fake.clone()),
            VaultPlans::for_owner(auth.clone(), alice()),
            "inst01",
        );
        let names = sync.ensure_owner(&alice()).await.unwrap();
        assert_eq!(fake.secret_value(&names[1]).as_deref(), Some("valid"));
        put(&auth, alice(), "a", &tokens(reason, -60));
        assert_eq!(sync.tick(&[alice()]).await, vec![alice()]);
        assert_eq!(fake.secret_value(&names[1]).as_deref(), Some(UNLINKED));
    }
}

#[tokio::test]
async fn owner_boundary_covers_metadata_account_ids_and_bearers() {
    let dir = tempfile::tempdir().unwrap();
    let auth = manager(&dir);
    let bob = Owner::Zid {
        user_id: "bob".into(),
    };
    put(&auth, alice(), "a", &tokens("valid", 3600));
    let plans = VaultPlans::for_owner(auth.clone(), alice());
    assert!(!plans.owner_headers(&alice(), KIND).is_empty());
    for other in [bob, Owner::Local] {
        put(&auth, other.clone(), "b", &tokens("foreign", 3600));
        assert!(plans.linked(&other).is_empty());
        assert!(plans.accounts(&other, KIND).is_empty());
        assert!(plans.owner_headers(&other, KIND).is_empty());
        assert!(plans.account_headers(&other, KIND, "b").is_empty());
        assert!(plans.credential(&other, KIND, 0).await.unwrap().is_none());
        assert!(plans
            .account_credential(&alice(), KIND, "b", 0)
            .await
            .unwrap()
            .is_none());
        if other == Owner::Local {
            assert!(VaultPlans::for_owner(auth.clone(), other.clone())
                .linked(&other)
                .is_empty());
        }
    }
}
