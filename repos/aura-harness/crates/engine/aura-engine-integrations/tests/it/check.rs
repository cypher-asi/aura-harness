//! `Registry::check`, what the Integrations panel fills a row in with:
//! status and stored credential together, under one time limit that
//! neither a hung status nor a hung store gets past.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use async_trait::async_trait;
use aura_engine_integrations::{
    AuthKind, Check, HealthReport, Integration, IntegrationContext, IntegrationError,
    IntegrationId, KeyAuth, Manifest, MemorySecrets, Registry, Secret, SecretStore, Status,
};
use std::sync::Arc;
use std::time::{Duration, Instant};

const LIMIT: Duration = Duration::from_millis(100);

/// A service signed in with a key, whose status hangs when `hangs`.
struct Service {
    manifest: Manifest,
    hangs: bool,
}

fn service(id: &str, hangs: bool) -> Arc<dyn Integration> {
    let mut manifest = Manifest::new(IntegrationId::new(id).unwrap(), id);
    manifest.auth = AuthKind::ApiKey(KeyAuth {
        label: "API key".to_string(),
        env: Vec::new(),
        hint: "add a key".to_string(),
    });
    Arc::new(Service { manifest, hangs })
}

#[async_trait]
impl Integration for Service {
    fn manifest(&self) -> &Manifest {
        &self.manifest
    }

    async fn status(&self, ctx: &IntegrationContext) -> Status {
        if self.hangs {
            std::future::pending::<()>().await;
        }
        aura_engine_integrations::default_status(&self.manifest, ctx)
    }

    async fn health(&self, _ctx: &IntegrationContext) -> Result<HealthReport, IntegrationError> {
        Ok(HealthReport::new("ok"))
    }
}

fn registry(secrets: Arc<dyn SecretStore>, services: Vec<Arc<dyn Integration>>) -> Registry {
    let mut registry = Registry::new(secrets).with_timeout(LIMIT);
    for service in services {
        registry.add(service).unwrap();
    }
    registry
}

#[tokio::test]
async fn a_check_reports_the_status_and_the_stored_key() {
    let secrets = Arc::new(MemorySecrets::default());
    let id = IntegrationId::new("keyed").unwrap();
    secrets.put(&id, &Secret::new("k")).unwrap();
    let registry = registry(
        secrets,
        vec![service("keyed", false), service("bare", false)],
    );
    let keyed = registry.check("keyed").await;
    assert!(keyed.status.is_connected(), "{keyed:?}");
    assert!(keyed.stored);
    let bare = registry.check("bare").await;
    assert!(
        matches!(bare.status, Status::NotConnected { .. }),
        "{bare:?}"
    );
    assert!(!bare.stored);
}

#[tokio::test]
async fn a_hanging_status_ends_at_the_time_limit() {
    let registry = registry(
        Arc::new(MemorySecrets::default()),
        vec![service("stuck", true)],
    );
    let started = Instant::now();
    let Check { status, .. } = registry.check("stuck").await;
    assert!(started.elapsed() < Duration::from_secs(5));
    assert!(matches!(status, Status::Misconfigured { .. }), "{status:?}");
}

/// A store whose every read takes a second.
#[derive(Default)]
struct SlowStore;

impl SecretStore for SlowStore {
    fn get(&self, _id: &IntegrationId) -> Result<Option<Secret>, IntegrationError> {
        std::thread::sleep(Duration::from_secs(1));
        Ok(None)
    }

    fn put(&self, _id: &IntegrationId, _secret: &Secret) -> Result<(), IntegrationError> {
        Ok(())
    }

    fn remove(&self, _id: &IntegrationId) -> Result<bool, IntegrationError> {
        Ok(false)
    }
}

#[tokio::test]
async fn a_hung_store_read_ends_at_the_time_limit_too() {
    let registry = registry(Arc::new(SlowStore), vec![service("svc", false)]);
    let started = Instant::now();
    let check = registry.check("svc").await;
    assert!(
        started.elapsed() < Duration::from_millis(800),
        "{:?}",
        started.elapsed()
    );
    let Status::Misconfigured { why } = &check.status else {
        panic!("{check:?}");
    };
    assert!(why.contains("took longer"), "{why}");
    assert!(!check.stored);
}

#[tokio::test]
async fn an_unknown_integration_checks_as_misconfigured() {
    let registry = registry(Arc::new(MemorySecrets::default()), Vec::new());
    let check = registry.check("nobody").await;
    assert!(matches!(check.status, Status::Misconfigured { .. }));
}
