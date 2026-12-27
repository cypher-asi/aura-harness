//! A made hub keeps the release it was restored from: a newer published
//! release is never installed on it, never a new attempt and never a
//! destroy. A failed wake leaves it asleep; a failed new hub is cleaned
//! up.

use super::boxd::{BoxdError, BuildSnapshot, Vm, VmStatus, LABEL_ROLE, LABEL_USER, ROLE_HUB};
use super::fake::FakeBoxd;
use super::making::MakeState;
use super::tests::{boxd_with_releases, release, Rows};
use super::{Clock, CloudHubs, MakeError, Makings, MemoryMakings};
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
            boxd: boxd_with_releases(),
            makings: Arc::new(MemoryMakings::default()),
            rows: Rows::new(),
            now: Arc::new(AtomicI64::new(NOW)),
        }
    }

    pub(super) fn hubs(&self) -> CloudHubs {
        let now = Arc::clone(&self.now);
        let clock: Clock = Arc::new(move || now.load(Ordering::SeqCst));
        CloudHubs {
            slots: None,
            recovery: Default::default(),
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

    /// Make the hub from `release` until it is ready, polling as a desktop
    /// does (a woken machine takes a poll to come up).
    pub(super) async fn made(&self, release: &BuildSnapshot) {
        for _ in 0..5 {
            let made = self.hubs().make(&self.rows.owner(), release).await.unwrap();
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
    world.made(&release('a')).await;
    let before = world.boxd.calls().len();
    world.later(120 * DAY_MS);
    world.made(&release('a')).await;
    assert_eq!(world.boxd.calls().len(), before, "{:?}", world.boxd.calls());
}

#[tokio::test]
async fn the_setup_job_checks_the_restored_release_and_is_given_nothing() {
    let world = World::new();
    world.made(&release('a')).await;
    {
        let state = world.boxd.state();
        let job = state
            .calls
            .iter()
            .find(|call| call.contains("systemd-run"))
            .expect("the setup job");
        let position = |part: &str| state.calls.iter().position(|c| c.contains(part)).unwrap();
        let steps = [
            "systemd-run",
            "hub cloud-setup check",
            "hub cloud-setup machine-file",
            "aura hub key",
            "aura hub granted",
            "systemctl restart aura-hub.service",
        ];
        assert!(steps.windows(2).all(|w| position(w[0]) < position(w[1])));
        assert!(job.contains(&"a".repeat(64)), "{job}");
        assert!(!job.contains("curl") && !job.contains("https://"), "{job}");
        assert!(
            state
                .stdins
                .iter()
                .all(|(command, _)| !command.contains("systemd-run")),
            "nothing on the job's stdin"
        );
    }
    let kept = world.makings.get(world.rows.tenant).await.unwrap().unwrap();
    assert_eq!(kept.sha256, Some("a".repeat(64)));
    assert_eq!(kept.build, Some("a".repeat(16)));
}

#[tokio::test]
async fn a_newer_release_leaves_the_made_hub_as_it_is_and_says_so() {
    let world = World::new();
    world.made(&release('a')).await;
    let before = world.boxd.calls().len();
    let answer = world
        .hubs()
        .make(&world.rows.owner(), &release('b'))
        .await
        .unwrap();
    assert_eq!(answer.state, MakeState::Ready);
    assert_eq!(answer.sha256, Some("a".repeat(64)));
    let reason = answer.reason.unwrap();
    assert!(
        reason.contains(&"b".repeat(16)) && reason.contains("made again"),
        "{reason}"
    );
    assert_eq!(world.boxd.calls().len(), before, "{:?}", world.boxd.calls());
    let kept = world.makings.get(world.rows.tenant).await.unwrap().unwrap();
    assert_eq!(kept.reason, None, "the note is the answer's, not the row's");
    assert_eq!(world.count("DestroyVm"), 0);
}

#[tokio::test]
async fn a_wake_that_fails_leaves_the_hub_asleep_never_destroyed() {
    let world = World::new();
    world.made(&release('a')).await;
    world.hubs().sleep(&world.rows.owner()).await.unwrap();
    world.boxd.fail_next(
        "StartVm",
        BoxdError::Failed {
            op: "StartVm",
            why: "refused".into(),
        },
    );
    let after = world
        .hubs()
        .make(&world.rows.owner(), &release('a'))
        .await
        .unwrap();
    assert_eq!(after.state, MakeState::Ready);
    assert!(after.asleep);
    assert!(after.reason.unwrap().contains("stays asleep"));
    assert_eq!(world.count("DestroyVm"), 0);
}

#[tokio::test]
async fn a_new_hub_whose_release_check_fails_is_cleaned_up() {
    let world = World::new();
    world.boxd.state().setup_exit = 3;
    let failed = world
        .hubs()
        .make(&world.rows.owner(), &release('a'))
        .await
        .unwrap();
    assert_eq!(failed.state, MakeState::Failed, "{failed:?}");
    assert!(failed.reason.unwrap().contains("exited with 3"));
    assert_eq!(world.count("DestroyVm"), 1);
    assert!(world.boxd.state().machines.is_empty());
}

#[tokio::test]
async fn retry_after_failed_setup_reinstalls_before_granting_and_starting_once() {
    let world = World::new();
    world.boxd.state().setup_exit = 1;
    let failed = world
        .hubs()
        .make(&world.rows.owner(), &release('a'))
        .await
        .unwrap();
    assert_eq!(failed.state, MakeState::Failed);
    assert!(!failed.cleanup_pending);
    let count = |part: &str| {
        world
            .boxd
            .calls()
            .iter()
            .filter(|c| c.contains(part))
            .count()
    };
    assert_eq!(count("aura hub granted"), 0);
    assert_eq!(count("systemctl restart aura-hub.service"), 0);
    world.later(1000);
    world.boxd.state().setup_exit = 0;
    world.made(&release('a')).await;
    assert_eq!(count("systemd-run"), 2);
    assert_eq!(count("aura hub granted"), 1);
    assert_eq!(count("systemctl restart aura-hub.service"), 1);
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
    let made = world.hubs().make(&world.rows.owner(), &release('a')).await;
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
