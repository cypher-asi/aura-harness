//! A hung keyring ends a credential request with a passing error, in
//! time, instead of holding it.

use super::*;
use crate::vault::os_keyring::fake::FakeKeyring;

#[tokio::test(flavor = "multi_thread", worker_threads = 1)]
async fn a_hung_keyring_is_unavailable_for_now() {
    let dir = tempfile::tempdir().unwrap();
    let (keyring, fake) = FakeKeyring::spawn(std::time::Duration::from_millis(300));
    let now = Utc::now();
    let link = LinkedAccount {
        id: "l1".into(),
        provider: ProviderKind::Claude,
        owner: Owner::Local,
        subject: "sub".into(),
        label: "sub@b.c".into(),
        client_id: "client".into(),
        plan_enabled: true,
        expires_at: now + Duration::hours(1),
        created_at: now,
        status: aura_core_auth::LinkStatus::Active,
        plan: None,
        token_tail: None,
    };
    Vault::with_keyring(dir.path(), keyring.clone())
        .put_link(&link, &grant("access-1", 3600, 0).tokens)
        .unwrap();
    fake.hold(&format!("{}:", ProviderKind::Claude.id()));

    let manager = AuthManager::with_identity(
        Vault::with_keyring(dir.path(), keyring),
        Arc::new(FakeZid::default()),
    )
    .with_subscription(Arc::new(FakeSub::default()));
    let err = manager
        .inference_credential_for(&Owner::Local, ProviderKind::Claude, 0)
        .await
        .unwrap_err();
    fake.release();

    match err {
        ProviderError::Unavailable(said) => {
            assert!(said.contains("did not answer within 300ms"), "{said}");
            assert!(said.contains("try again"), "{said}");
        }
        other => panic!("expected Unavailable, got {other:?}"),
    }
}
