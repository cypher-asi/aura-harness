//! [`FakeBackend`]: the launch router over the fakes, as the client's
//! tests serve it in process. A request is signed in when it carries
//! `Authorization: Bearer <TOKEN>`.

use super::{CountingEntropy, FakeClock, FakeProvider, MemoryStore, ScriptedNode};
use crate::phases::{Access, Caller, Prerequisites};
use crate::record::{Release, Snapshot};
use crate::routes::{Backend, Session};
use crate::wire::{messages, LaunchFailure};
use async_trait::async_trait;
use axum::http::{header, request::Parts};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};

/// The build the fake node runs and the release pins.
pub const BUILD: &str = "a1b2c3d4e5f60718";
/// The account's primary machine name.
pub const BASE: &str = "aura-vm-0123456789abcdef0123456789abcdef";
/// The bearer a signed-in request carries.
pub const TOKEN: &str = "fake-zid-token";

/// The release the fakes serve: ready, with [`BUILD`].
#[must_use]
pub fn release() -> Release {
    Release {
        build: BUILD.into(),
        commit: "c".repeat(40),
        sha256: "5".repeat(64),
        snapshot: Snapshot {
            id: "snap-1".into(),
            name: "release-1".into(),
            version: 1,
        },
    }
}

/// One tenant's launches over the fakes. Its fields are shared with the
/// sessions it hands out, so a test changes them between requests.
pub struct FakeBackend {
    pub provider: FakeProvider,
    pub node: ScriptedNode,
    pub store: MemoryStore,
    pub clock: FakeClock,
    pub entropy: CountingEntropy,
    caller: Mutex<Caller>,
    prerequisites: Mutex<Prerequisites>,
    requests: AtomicU64,
}

impl Default for FakeBackend {
    fn default() -> Self {
        let (provider, node) = FakeProvider::new(BUILD);
        Self {
            provider,
            node,
            store: MemoryStore::default(),
            clock: FakeClock::default(),
            entropy: CountingEntropy::default(),
            caller: Mutex::new(Caller {
                fresh: true,
                access: Access::Writer,
                user: "user-1".into(),
                owner: "0123abcd".into(),
                machine_base: BASE.into(),
            }),
            prerequisites: Mutex::new(Prerequisites {
                schema: crate::phases::SCHEMA_NEEDED,
                release: Some(release()),
            }),
            requests: AtomicU64::new(0),
        }
    }
}

impl FakeBackend {
    /// The fakes with `node` answering on every machine, and a release of
    /// `build`: for tests that put a real node behind the router.
    #[must_use]
    pub fn with_node(node: Arc<dyn super::NodeHandler>, build: &str) -> Self {
        let mut release = release();
        build.clone_into(&mut release.build);
        let (_, scripted) = FakeProvider::new(build);
        Self {
            provider: FakeProvider::with_node(node),
            node: scripted,
            prerequisites: Mutex::new(Prerequisites {
                schema: crate::phases::SCHEMA_NEEDED,
                release: Some(release),
            }),
            ..Self::default()
        }
    }

    /// The router over these fakes.
    pub fn router(self: &Arc<Self>) -> axum::Router {
        crate::routes::router(Arc::clone(self))
    }

    /// The caller every signed-in request is, to change.
    pub fn caller(&self) -> MutexGuard<'_, Caller> {
        self.caller
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    /// What a start finds, to change.
    pub fn prerequisites(&self) -> MutexGuard<'_, Prerequisites> {
        self.prerequisites
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }
}

fn signed_in(parts: &Parts) -> bool {
    parts
        .headers
        .get(header::AUTHORIZATION)
        .and_then(|value| value.to_str().ok())
        .is_some_and(|value| value == format!("Bearer {TOKEN}"))
}

#[async_trait]
impl Backend for FakeBackend {
    async fn session(&self, parts: &mut Parts) -> Result<Session, LaunchFailure> {
        if !signed_in(parts) {
            return Err(messages::sign_in_required());
        }
        Ok(Session {
            caller: self.caller().clone(),
            provider: Arc::new(self.provider.clone()),
            store: Arc::new(self.store.clone()),
            clock: Arc::new(self.clock.clone()),
            entropy: Arc::new(self.entropy.clone()),
        })
    }

    async fn prerequisites(&self, _session: &Session) -> Prerequisites {
        self.prerequisites().clone()
    }

    fn request_id(&self) -> String {
        format!("request-{}", self.requests.fetch_add(1, Ordering::SeqCst))
    }
}
