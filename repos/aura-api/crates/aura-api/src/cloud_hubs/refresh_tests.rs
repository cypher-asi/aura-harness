//! Refreshing a made hub onto the caller's build: a new build, never a
//! new attempt and never a destroy; and a build a hub mustn't run makes
//! nothing.

use super::boxd::{Vm, VmStatus, LABEL_ROLE, LABEL_USER, ROLE_HUB};
use super::fake::FakeBoxd;
use super::making::MakeState;
use super::tests::{boxd_with_holder, build, Rows, HOLDER};
use super::{Clock, CloudBuildSource, CloudHubs, MakeError, Makings, MemoryMakings};
use std::collections::BTreeMap;
use std::sync::atomic::{AtomicI64, Ordering};
use std::sync::Arc;
use std::time::Duration;

const NOW: i64 = 1_800_000_000_000;
const DAY_MS: i64 = 24 * 60 * 60 * 1000;

pub(super) struct World {
    pub(super) boxd: FakeBoxd,
    pub(super) makings: Arc<MemoryMakings>,
    pub(super) rows: Rows,
    now: Arc<AtomicI64>,
}

impl World {
    pub(super) fn new() -> Self {
        Self {
            boxd: boxd_with_holder(),
            makings: Arc::new(MemoryMakings::default()),
            rows: Rows::new(),
            now: Arc::new(AtomicI64::new(NOW)),
        }
    }

    pub(super) fn hubs(&self) -> CloudHubs {
        let now = Arc::clone(&self.now);
        let clock: Clock = Arc::new(move || now.load(Ordering::SeqCst));
        CloudHubs {
            releases: None,
            slots: None,
            recovery: Default::default(),
            vm_accounts: Default::default(),
            coordinator_slots: false,
            boxd: Arc::new(self.boxd.clone()),
            makings: Arc::clone(&self.makings) as Arc<dyn Makings>,
            launches: Arc::new(crate::launches::MakingsLaunches::new(
                Arc::clone(&self.makings) as Arc<dyn Makings>,
            )),
            api_origin: "https://api.aura.test".to_string(),
            clock,
            budget: Duration::from_secs(5),
        }
    }

    pub(super) fn later(&self, ms: i64) {
        self.now.fetch_add(ms, Ordering::SeqCst);
    }

    pub(super) fn count(&self, op: &str) -> usize {
        self.boxd
            .calls()
            .iter()
            .filter(|call| call.starts_with(op))
            .count()
    }

    /// Make the hub run `build` until it is ready, polling as a desktop
    /// does (a woken machine takes a poll to come up).
    pub(super) async fn made(&self, build: &CloudBuildSource) {
        for _ in 0..5 {
            let made = self.hubs().make(&self.rows.owner(), build).await.unwrap();
            if made.state != MakeState::Making {
                assert_eq!(made.state, MakeState::Ready, "{made:?}");
                return;
            }
        }
        panic!("the hub wasn't made in 5 polls");
    }
}

#[tokio::test]
async fn a_hub_on_the_current_build_is_left_alone_even_months_later() {
    // It has no key to rotate (C34), so nothing is due: a flip doesn't
    // restart it.
    let world = World::new();
    world.made(&build('a')).await;
    let before = world.boxd.calls().len();
    world.later(120 * DAY_MS);
    world.made(&build('a')).await;
    assert_eq!(world.boxd.calls().len(), before, "{:?}", world.boxd.calls());
}

#[tokio::test]
async fn the_hub_fetches_the_callers_build_from_its_holder_with_the_capability_on_stdin() {
    let world = World::new();
    world.made(&build('a')).await;
    let capability = "d".repeat(64);
    {
        let state = world.boxd.state();
        let (job, stdin) = state
            .stdins
            .iter()
            .find(|(command, _)| command.contains("systemd-run"))
            .expect("the setup job");
        let url = format!("https://{HOLDER}.boxd.sh/v1/builds/0123456789abcdef/packed");
        assert!(job.contains(&url), "{job}");
        assert!(!job.contains(&capability));
        assert_eq!(
            String::from_utf8_lossy(stdin),
            format!("Authorization: Bearer {capability}\n")
        );
        assert!(state.calls.iter().all(|call| !call.contains(&capability)));
    }
    let kept = world.makings.get(world.rows.tenant).await.unwrap().unwrap();
    assert_eq!(kept.holder.as_deref(), Some(HOLDER));
    let kept_text = serde_json::to_string(&kept).unwrap();
    assert!(
        !kept_text.contains(&capability),
        "the capability is never kept"
    );
}

#[tokio::test]
async fn a_new_build_is_installed_on_the_running_hub() {
    let world = World::new();
    world.made(&build('a')).await;
    world.made(&build('b')).await;
    let kept = world.makings.get(world.rows.tenant).await.unwrap().unwrap();
    assert_eq!(kept.sha256, Some("b".repeat(64)));
    let installed_b = world
        .boxd
        .calls()
        .iter()
        .any(|call| call.contains(&"b".repeat(64)));
    assert!(installed_b, "{:?}", world.boxd.calls());
    assert_eq!(world.count("DestroyVm"), 0);
}

#[tokio::test]
async fn a_refresh_that_fails_leaves_the_hub_running() {
    let world = World::new();
    world.made(&build('a')).await;
    world.boxd.state().setup_exit = 3;
    let after = world
        .hubs()
        .make(&world.rows.owner(), &build('b'))
        .await
        .unwrap();
    assert_eq!(after.state, MakeState::Ready);
    assert!(after.reason.unwrap().contains("runs as before"));
    assert_eq!(world.count("DestroyVm"), 0);
}

#[tokio::test]
async fn a_holder_that_isnt_a_build_holder_makes_nothing_and_counts_nothing() {
    let world = World::new();
    let mut member = FakeBoxd::holder("aura-member-x");
    member
        .labels
        .insert(LABEL_ROLE.to_string(), "agent".to_string());
    world.boxd.put_machine(member);
    let mut shared = FakeBoxd::holder("aura-builds-shared");
    shared.shared = true;
    world.boxd.put_machine(shared);
    world
        .boxd
        .put_foreign_machine(FakeBoxd::holder("aura-builds-elsewhere"));
    for holder in [
        "aura-member-x",
        "aura-builds-shared",
        "aura-builds-elsewhere",
        "aura-builds-gone",
    ] {
        let named = CloudBuildSource {
            holder: holder.to_string(),
            ..build('a')
        };
        let made = world.hubs().make(&world.rows.owner(), &named).await;
        assert!(matches!(made, Err(MakeError::BuildRefused(_))), "{made:?}");
    }
    assert_eq!(world.count("CreateVm"), 0);
    let kept = world.makings.get(world.rows.tenant).await.unwrap();
    assert!(kept.is_none(), "no attempt is recorded");
}

#[tokio::test]
async fn another_users_hub_in_the_org_refuses_a_hub_on_a_users_build() {
    let world = World::new();
    world.boxd.put_machine(Vm {
        name: "aura-hub-someone".to_string(),
        status: VmStatus::Running,
        isolated: true,
        shared: false,
        labels: BTreeMap::from([
            (LABEL_ROLE.to_string(), ROLE_HUB.to_string()),
            (LABEL_USER.to_string(), "another-user".to_string()),
        ]),
        region: "nyc".to_string(),
        domain: "aura-hub-someone.boxd.sh".to_string(),
    });
    let made = world.hubs().make(&world.rows.owner(), &build('a')).await;
    match made {
        Err(MakeError::OrgShared(machine)) => assert_eq!(machine, "aura-hub-someone"),
        other => panic!("{other:?}"),
    }
    assert_eq!(world.count("CreateVm"), 0);
    assert!(world
        .makings
        .get(world.rows.tenant)
        .await
        .unwrap()
        .is_none());
}
