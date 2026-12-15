use super::*;
use crate::fake::FakeProvider;
use crate::plans::{PlanSync, UNLINKED};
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

#[tokio::test]
async fn managed_plan_uses_only_the_selected_owners_refreshed_access_and_account() {
    use aura_core_auth::ZidSession;
    use serde_json::json;

    let dir = tempfile::tempdir().unwrap();
    let auth = manager(&dir);
    let provider = crate::managed::ManagedProvider::new(auth.clone()).unwrap();
    let hash = blake3::hash(b"aura-owner:zid:alice").to_hex();
    let name = format!("aura-vm-{}", &hash[..32]);
    put(&auth, alice(), "a", &tokens("old", -60));
    assert!(provider.plan(&name, KIND).await.is_err());
    auth.vault()
        .save_zid_session(&ZidSession {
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
    assert!(provider.plan("aura-vm-foreign", KIND).await.is_err());
    assert!(provider.plan(&name, ProviderKind::Claude).await.is_err());
    let grant = provider.plan(&name, KIND).await.unwrap();
    assert_eq!(
        grant,
        json!({"provider":"chatgpt","access_token":"new","account_id":"account-a"})
    );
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
