//! Username-and-password sign-in (`AuthKind::Login`): Connect checks the
//! pair before storing it as one credential, the vault keeps it as a
//! login entry, and the sealed file refuses it.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use async_trait::async_trait;
use aura_engine_integrations::{
    AuthKind, HealthReport, Integration, IntegrationContext, IntegrationError, IntegrationId,
    LoginAuth, Manifest, MemorySecrets, Registry, SealedSecrets, Secret, SecretStore, Status,
    VaultSecrets,
};
use aura_store_vault::{SecretKind, SystemClock, Vault};
use std::sync::Arc;

/// A service that signs in as `alice` with `hunter2` only.
struct Account(Manifest);

fn account() -> Arc<Account> {
    let mut manifest = Manifest::new(IntegrationId::new("account").unwrap(), "Account");
    manifest.auth = AuthKind::Login(LoginAuth {
        username_label: "Username".to_string(),
        password_label: "Password".to_string(),
        hint: "from the service's sign-up page".to_string(),
    });
    Arc::new(Account(manifest))
}

#[async_trait]
impl Integration for Account {
    fn manifest(&self) -> &Manifest {
        &self.0
    }

    async fn health(&self, ctx: &IntegrationContext) -> Result<HealthReport, IntegrationError> {
        let secret = ctx.require_secret("sign in")?;
        if secret.username() == Some("alice") && secret.expose() == "hunter2" {
            Ok(HealthReport::new("signed in as alice"))
        } else {
            Err(IntegrationError::Http {
                id: ctx.id().clone(),
                status: 401,
                message: "wrong username or password".to_string(),
            })
        }
    }
}

fn registry(secrets: Arc<dyn SecretStore>) -> Registry {
    let mut registry = Registry::new(secrets);
    registry.add(account()).unwrap();
    registry
}

#[tokio::test]
async fn a_login_is_checked_then_kept_in_the_vault_as_one_entry() {
    let vault = Arc::new(Vault::in_memory(Arc::new(SystemClock)));
    let registry = registry(Arc::new(VaultSecrets::new(Arc::clone(&vault))));
    let wrong = registry.connect_login("account", "alice", "nope").await;
    assert!(wrong.is_err());
    assert!(vault.list().unwrap().is_empty(), "nothing stored");

    let report = registry
        .connect_login("account", " alice ", "hunter2")
        .await
        .unwrap();
    assert_eq!(report.summary, "signed in as alice");
    let entries = vault.list().unwrap();
    assert_eq!(entries[0].kind, SecretKind::UsernamePassword);
    let status = registry.status("account").await.unwrap();
    assert!(matches!(status, Status::Connected { .. }), "{status:?}");
    // The stored login reaches the health check whole.
    assert_eq!(
        registry.test("account").await.unwrap().summary,
        "signed in as alice"
    );
}

#[tokio::test]
async fn a_key_is_refused_and_a_login_needs_both_halves() {
    let registry = registry(Arc::new(MemorySecrets::default()));
    let key = registry.connect("account", Secret::new("k")).await;
    assert!(key.unwrap_err().to_string().contains("takes no key"));
    let half = registry.connect_login("account", "alice", "").await;
    assert!(half.unwrap_err().to_string().contains("both needed"));
    let blank = registry.connect_login("account", "  ", "hunter2").await;
    assert!(blank.is_err());
}

#[test]
fn the_sealed_file_refuses_a_login_and_debug_hides_both_halves() {
    let dir = tempfile::tempdir().unwrap();
    let file = SealedSecrets::new(dir.path().join("secrets.sealed"), &[3; 32]);
    let login = Secret::login("alice", "hunter2");
    let id = IntegrationId::new("account").unwrap();
    assert!(file.put(&id, &login).is_err());
    let shown = format!("{login:?} {login}");
    assert!(
        !shown.contains("alice") && !shown.contains("hunter2"),
        "{shown}"
    );
}
