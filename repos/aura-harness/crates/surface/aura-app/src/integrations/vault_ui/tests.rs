use super::*;
use async_trait::async_trait;
use aura_core_types::Access;
use aura_engine_integrations::builtin::BuiltinOptions;
use aura_engine_integrations::{
    AuthKind, HealthReport, Integration, IntegrationContext, IntegrationError, IntegrationId,
    KeyAuth, Manifest, Registry, VaultSecrets,
};
use aura_store_vault::{AuditAction, SystemClock};
use aura_ui::events::{VaultCloud, VaultEntryState};

/// An integration whose health check passes only for the key `good`.
struct Picky(Manifest);

#[async_trait]
impl Integration for Picky {
    fn manifest(&self) -> &Manifest {
        &self.0
    }

    async fn health(&self, ctx: &IntegrationContext) -> Result<HealthReport, IntegrationError> {
        if ctx.secret().is_some_and(|key| key.expose() == "good") {
            Ok(HealthReport::new("signed in"))
        } else {
            Err(IntegrationError::BadConfig {
                id: self.0.id.clone(),
                key: "key".to_string(),
                message: "refused".to_string(),
            })
        }
    }
}

fn service() -> Integrations {
    let vault = Arc::new(Vault::in_memory(Arc::new(SystemClock)));
    let mut registry = Registry::new(Arc::new(VaultSecrets::new(Arc::clone(&vault))));
    let mut manifest = Manifest::new(IntegrationId::new("picky").unwrap(), "Picky");
    manifest.auth = AuthKind::ApiKey(KeyAuth {
        label: "Key".to_string(),
        env: Vec::new(),
        hint: String::new(),
    });
    registry.add(Arc::new(Picky(manifest))).unwrap();
    Integrations::with_registry(registry, BuiltinOptions::default()).with_vault(vault)
}

fn add(name: &str, secret: &str) -> VaultAction {
    VaultAction::Add {
        name: name.to_string(),
        kind: VaultKind::Generic,
        username: None,
        secret: secret.to_string(),
    }
}

async fn said(service: &Integrations, action: VaultAction) -> (bool, String) {
    service.run_vault(action).await.said.unwrap()
}

#[tokio::test]
async fn an_added_entry_is_listed_without_its_value() {
    let service = service();
    let (ok, text) = said(&service, add("notes.pin", "4242-secret")).await;
    assert!(ok, "{text}");
    let screen = service.vault_screen(Some((ok, text)), None).await;
    assert!(!screen.persistent, "an in-memory vault");
    let entry = &screen.entries[0];
    assert_eq!(entry.name, "notes.pin");
    assert_eq!(entry.kind, VaultKind::Generic);
    assert_eq!(entry.state, VaultEntryState::Ok);
    assert_eq!(entry.fingerprint.len(), 8);
    let shown = format!("{screen:?}");
    assert!(!shown.contains("4242-secret"), "{shown}");
    assert_eq!(screen.note.unwrap().seq, 1);
}

#[tokio::test]
async fn an_integrations_key_is_checked_before_it_is_stored() {
    let service = service();
    let (ok, _) = said(&service, add("integration.picky", "bad")).await;
    assert!(!ok, "the health check refused it");
    assert!(service.vault().list().unwrap().is_empty());
    let rotate = VaultAction::Rotate {
        name: "integration.picky".to_string(),
        username: None,
        secret: "good".to_string(),
    };
    let (ok, text) = said(&service, rotate).await;
    assert!(ok, "{text}");
    let entry = &service.vault().list().unwrap()[0];
    assert_eq!(entry.policy.integrations, vec!["picky".to_string()]);
}

#[tokio::test]
async fn a_reveal_copies_only_with_the_name_typed() {
    let service = service();
    said(&service, add("notes.pin", "4242")).await;
    let wrong = VaultAction::Reveal {
        name: "notes.pin".to_string(),
        typed: "notes".to_string(),
    };
    let refused = service.run_vault(wrong).await;
    assert!(refused.copy.is_none());
    assert!(!refused.said.unwrap().0);
    let right = VaultAction::Reveal {
        name: "notes.pin".to_string(),
        typed: "notes.pin".to_string(),
    };
    let (name, value) = service.run_vault(right).await.copy.unwrap();
    assert_eq!((name.as_str(), value.expose()), ("notes.pin", "4242"));
    let audit = service
        .run_vault(VaultAction::Audit { name: None })
        .await
        .audit
        .unwrap();
    let actions: Vec<&str> = audit.rows.iter().map(|row| row.action.as_str()).collect();
    assert_eq!(actions, ["reveal", "deny", "create"], "newest first");
    let deny = &audit.rows[1];
    assert!(deny.detail.as_deref().unwrap().contains("doesn't match"));
}

#[tokio::test]
async fn policy_and_delivery_changes_keep_the_rest() {
    let service = service();
    said(&service, add("notes.pin", "4242")).await;
    let name = "notes.pin".to_string();
    let changes = [
        VaultAction::SetIntegrations {
            name: name.clone(),
            integrations: vec!["picky".to_string()],
        },
        VaultAction::SetAccess {
            name: name.clone(),
            access: Access::Only {
                agents: Vec::new(),
                channels: vec!["c1".to_string()],
            },
        },
        VaultAction::SetCloud {
            name: name.clone(),
            cloud: VaultCloud::Proxy,
        },
    ];
    for change in changes {
        let (ok, text) = said(&service, change).await;
        assert!(ok, "{text}");
    }
    let screen = service.vault_screen(None, None).await;
    let entry = &screen.entries[0];
    assert_eq!(entry.integrations, vec!["picky".to_string()]);
    assert!(entry.access.allows("x", Some("c1")));
    assert_eq!(entry.cloud, VaultCloud::Proxy);
    assert_eq!(entry.version, 1, "no value changed");
}

#[tokio::test]
async fn delete_and_rekey_are_audited() {
    let service = service();
    said(&service, add("a.one", "1")).await;
    said(&service, add("b.two", "2")).await;
    let before = service.vault().list().unwrap()[1].fingerprint.clone();
    let (ok, text) = said(&service, VaultAction::Rekey).await;
    assert!(ok && text.contains("2 values"), "{text}");
    assert_ne!(service.vault().list().unwrap()[1].fingerprint, before);
    let delete = VaultAction::Delete {
        name: "a.one".to_string(),
    };
    assert!(said(&service, delete).await.0);
    let events = service.vault().audit(&AuditFilter::default()).unwrap();
    assert_eq!(events[0].action, AuditAction::Delete);
    assert_eq!(events[1].action, AuditAction::Rekey);
}
