//! The phases' shared test fixture, and the cross-phase properties
//! (`docs/cloud-boot/testing.md`, section 3).

mod cleaned;
mod concurrent;
mod interrupt;

use super::{advance, cancel, mark_ready, start, Access, Caller, Env, Failed, Prerequisites};
use crate::fake::{CountingEntropy, FakeClock, FakeProvider, MemoryStore, ScriptedNode};
use crate::record::{Launch, Release, Snapshot};
use crate::store::LaunchStore;
use crate::wire::{
    AdvanceRequest, Code, LaunchFailure, LaunchState, LaunchView, NodeToken, PlanAccess,
    ReadyRequest, StartRequest,
};
use std::sync::atomic::{AtomicU32, Ordering};
use uuid::Uuid;

pub(crate) const BUILD: &str = "a1b2c3d4e5f60718";
pub(crate) const BASE: &str = "aura-vm-0123456789abcdef0123456789abcdef";

/// Fakes, a caller allowed to launch, and a release that is ready.
pub(crate) struct Fixture {
    pub provider: FakeProvider,
    pub node: ScriptedNode,
    pub store: MemoryStore,
    pub clock: FakeClock,
    pub entropy: CountingEntropy,
    pub caller: Caller,
    pub prerequisites: Prerequisites,
    pub token: NodeToken,
    pub plan: Option<PlanAccess>,
    requests: AtomicU32,
}

pub(crate) fn release() -> Release {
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

impl Fixture {
    pub(crate) fn new() -> Self {
        let (provider, node) = FakeProvider::new(BUILD);
        Self {
            provider,
            node,
            store: MemoryStore::default(),
            clock: FakeClock::default(),
            entropy: CountingEntropy::default(),
            caller: Caller {
                fresh: true,
                access: Access::Writer,
                user: "user-1".into(),
                owner: "0123abcd".into(),
                machine_base: BASE.into(),
            },
            prerequisites: Prerequisites {
                schema: super::SCHEMA_NEEDED,
                release: Some(release()),
            },
            token: NodeToken::from_bytes([7; 32]),
            plan: None,
            requests: AtomicU32::new(0),
        }
    }

    pub(crate) fn env(&self) -> Env<'_> {
        Env {
            provider: &self.provider,
            store: &self.store,
            clock: &self.clock,
            entropy: &self.entropy,
        }
    }

    /// A start for the agent made of `agent`, with key `key`.
    pub(crate) fn request(&self, key: &str, agent: char) -> StartRequest {
        StartRequest {
            protocol: 1,
            agent: agent.to_string().repeat(64),
            install: "desktop".into(),
            idempotency_key: key.into(),
            node_token_hash: self.token.hash(),
            plan: self.plan.as_ref().map(PlanAccess::choice),
        }
    }

    pub(crate) async fn start(&self) -> Result<LaunchView, Failed> {
        self.start_with(&self.request("key-1", 'a')).await
    }

    pub(crate) async fn start_with(&self, request: &StartRequest) -> Result<LaunchView, Failed> {
        start(self.env(), &self.caller, &self.prerequisites, request).await
    }

    /// A fresh request id, as each HTTP request has.
    pub(crate) fn owner(&self) -> String {
        format!("request-{}", self.requests.fetch_add(1, Ordering::SeqCst))
    }

    pub(crate) fn advance_request(&self) -> AdvanceRequest {
        AdvanceRequest {
            protocol: 1,
            node_token: self.token.clone(),
            plan: self.plan.clone(),
        }
    }

    pub(crate) async fn advance(&self, id: Uuid) -> Result<LaunchView, Failed> {
        advance(
            self.env(),
            &self.caller,
            id,
            &self.advance_request(),
            &self.owner(),
        )
        .await
    }

    pub(crate) async fn cancel(&self, id: Uuid) -> Result<LaunchView, Failed> {
        cancel(self.env(), id, &self.owner()).await
    }

    pub(crate) async fn ready(&self, id: Uuid) -> Result<LaunchView, Failed> {
        let request = ReadyRequest {
            protocol: 1,
            commit: "e".repeat(40),
        };
        mark_ready(self.env(), id, &request, &self.owner()).await
    }

    /// Advance as a client does, waiting each `retry_after`, until the
    /// server phases end: `ready_server`, `failed` or anything not under
    /// way. Panics after 200 advances.
    pub(crate) async fn run(&self, id: Uuid) -> LaunchView {
        for _ in 0..200 {
            let view = self.advance(id).await.expect("advance");
            if !matches!(
                view.state,
                LaunchState::Running | LaunchState::Pending | LaunchState::CleanupPending
            ) {
                return view;
            }
            self.clock
                .advance_secs(view.retry_after.unwrap_or(0).max(1));
        }
        panic!("launch {id} never settled: {:?}", self.launch(id));
    }

    /// Start and run a launch; its id and how it ended.
    pub(crate) async fn launched(&self) -> (Uuid, LaunchView) {
        let started = self.start().await.expect("start");
        (started.id, self.run(started.id).await)
    }

    pub(crate) fn launch(&self, id: Uuid) -> Launch {
        self.store.contents().launches[&id].clone()
    }

    /// The launch's failure: its code and what the user is shown.
    pub(crate) fn failure(&self, id: Uuid) -> LaunchFailure {
        self.launch(id).body.failure.expect("a failure")
    }

    /// Machines left at the provider, and reservations left in the store.
    pub(crate) fn leftovers(&self) -> (usize, usize) {
        (
            self.provider.state().vms.len(),
            self.store.contents().rows.len(),
        )
    }
}

/// The refusal a start or advance answered with.
pub(crate) fn refused(result: Result<LaunchView, Failed>) -> LaunchFailure {
    match result {
        Err(Failed::Launch(failure)) => failure,
        other => panic!("expected a refusal, got {other:?}"),
    }
}

/// A failure is well formed: a message, a next action, nothing from a
/// provider reply, and its code known.
pub(crate) fn well_formed(failure: &LaunchFailure) {
    assert!(failure.message.len() > 10, "{failure:?}");
    assert!(failure.code.is_known(), "{failure:?}");
    assert_ne!(failure.next, crate::wire::Next::Unknown, "{failure:?}");
    assert!(
        !failure.message.contains("fake:"),
        "instance ids are provider text: {failure:?}"
    );
}

#[tokio::test]
async fn a_launch_runs_to_ready_with_one_machine_and_one_reservation() {
    let f = Fixture::new();
    let (id, view) = f.launched().await;
    assert_eq!(view.state, LaunchState::ReadyServer, "{view:?}");
    let machine = view.machine.expect("the machine");
    assert_eq!(machine.name, BASE);
    assert_eq!(
        machine.domain.as_deref(),
        Some(format!("{BASE}.boxd.sh").as_str())
    );
    assert_eq!(machine.node.expect("claimed").build, BUILD);
    assert_eq!(f.leftovers(), (1, 1));
    assert_eq!(f.ready(id).await.unwrap().state, LaunchState::Ready);
    assert_eq!(
        f.ready(id).await.unwrap().state,
        LaunchState::Ready,
        "ready twice"
    );
    let calls = f.provider.calls_of(crate::fake::Call::Create);
    assert_eq!(calls, vec![BASE.to_owned()], "exactly one create");
    let instance = f.launch(id).instance.expect("recorded");
    let state = f.provider.state();
    for set in [
        &state.pinned,
        &state.unchallenged,
        &state.retained,
        &state.enrolled,
    ] {
        assert!(set.contains(&instance), "secured: {instance}");
    }
}

#[tokio::test]
async fn a_cancelled_launch_is_cleaned_and_failed() {
    let f = Fixture::new();
    let (id, _) = f.launched().await;
    let view = f.cancel(id).await.unwrap();
    assert_eq!(view.state, LaunchState::Failed, "{view:?}");
    assert_eq!(view.cleanup, crate::wire::CleanupState::Done);
    assert_eq!(f.leftovers(), (0, 0));
    assert_eq!(
        f.cancel(id).await.unwrap().state,
        LaunchState::Failed,
        "cancel twice"
    );
}

#[tokio::test]
async fn another_token_changes_nothing() {
    let f = Fixture::new();
    let started = f.start().await.unwrap();
    let mut request = f.advance_request();
    request.node_token = NodeToken::from_bytes([8; 32]);
    let refusal = refused(advance(f.env(), &f.caller, started.id, &request, "x").await);
    assert_eq!(refusal.code, Code::NodeTokenMismatch);
    assert_eq!(refusal.launch, Some(started.id));
    assert_eq!(f.launch(started.id).phase, crate::wire::Phase::Create);
    assert!(f.provider.calls_of(crate::fake::Call::Create).is_empty());
}

#[tokio::test]
async fn an_unknown_launch_is_not_found() {
    let f = Fixture::new();
    assert_eq!(f.advance(Uuid::nil()).await, Err(Failed::NotFound));
    assert_eq!(f.store.get(Uuid::nil()).await.unwrap(), None);
}
