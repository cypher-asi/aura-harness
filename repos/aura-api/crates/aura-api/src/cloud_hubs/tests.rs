use super::boxd::{BuildSnapshot, Capture};
use super::fake::FakeBoxd;
use super::making::{machine_name, MakeState, Making, Step, DAY_MS, STARTS_PER_DAY};
use super::{CloudHubs, Makings, MemoryMakings, Owner, LEASE_MS};
use crate::auth::{Caller, ZosUserId};
use crate::hub_auth::{HubAuth, MemoryHubGrants};
use crate::hubs::MemoryHubs;
use aura_db::{Tenant, Uuid};
use std::sync::Arc;
use std::time::Duration;

const NOW: i64 = 1_800_000_000_000;

/// The releases [`boxd_with_releases`] holds the captures of.
const PUBLISHED: [char; 3] = ['a', 'b', 'c'];

/// The release CI published whose sha256 is `sha` repeated.
pub(super) fn release(sha: char) -> BuildSnapshot {
    BuildSnapshot {
        build: sha.to_string().repeat(16),
        commit: "c".repeat(40),
        sha256: sha.to_string().repeat(64),
        snapshot: Capture {
            id: format!("snapshot:{sha}"),
            name: format!("aura-image-{sha}"),
            version: 1,
        },
    }
}

/// boxd holding the first capture of each [`PUBLISHED`] release.
pub(super) fn boxd_with_releases() -> FakeBoxd {
    let boxd = FakeBoxd::new();
    for sha in PUBLISHED {
        let capture = release(sha).snapshot;
        boxd.state().captures.insert(capture.id.clone(), capture);
    }
    boxd
}

fn hubs(boxd: &FakeBoxd, makings: Arc<MemoryMakings>) -> CloudHubs {
    CloudHubs {
        slots: None,
        recovery: Default::default(),
        coordinator_slots: false,
        boxd: Arc::new(boxd.clone()),
        launches: Arc::new(crate::launches::MakingsLaunches::new(makings.clone())),
        makings,
        api_origin: "https://api.aura.test".to_string(),
        clock: Arc::new(|| NOW),
        budget: Duration::from_secs(5),
    }
}

pub(super) struct Rows {
    hubs: MemoryHubs,
    grants: MemoryHubGrants,
    auth: HubAuth,
    caller: Caller,
    pub(super) tenant: Tenant,
}

impl Rows {
    pub(super) fn new() -> Self {
        Self {
            hubs: MemoryHubs::default(),
            grants: MemoryHubGrants::default(),
            auth: HubAuth::new(None, "https://api.aura.test"),
            caller: Caller {
                user: ZosUserId::new("zid-user").unwrap(),
                session_id: Some("s".to_string()),
                authenticated_at: None,
            },
            tenant: Tenant {
                org_id: Uuid::now_v7(),
                user_id: Uuid::now_v7(),
            },
        }
    }

    pub(super) fn owner(&self) -> Owner<'_> {
        Owner {
            tenant: self.tenant,
            caller: &self.caller,
            hubs: &self.hubs,
            grants: &self.grants,
            hub_auth: &self.auth,
        }
    }
}

#[tokio::test]
async fn a_request_while_another_holds_the_lease_runs_no_step() {
    let boxd = boxd_with_releases();
    let makings = Arc::new(MemoryMakings::default());
    let rows = Rows::new();
    let mut held = Making::start(machine_name(rows.tenant.user_id), None, NOW);
    held.lease_until_ms = NOW + LEASE_MS;
    makings.put(rows.tenant, &held).await.unwrap();
    let seen = hubs(&boxd, makings)
        .make(&rows.owner(), &release('a'))
        .await
        .unwrap();
    assert_eq!(seen.step, Step::Machine);
    assert!(boxd.calls().is_empty(), "{:?}", boxd.calls());
}

#[tokio::test]
async fn a_lease_past_its_time_is_taken_over() {
    let boxd = boxd_with_releases();
    let makings = Arc::new(MemoryMakings::default());
    let rows = Rows::new();
    let mut held = Making::start(machine_name(rows.tenant.user_id), None, NOW);
    held.lease_until_ms = NOW - 1;
    makings.put(rows.tenant, &held).await.unwrap();
    let made = hubs(&boxd, Arc::clone(&makings))
        .make(&rows.owner(), &release('a'))
        .await
        .unwrap();
    assert_eq!(made.state, MakeState::Ready);
    let kept = makings.get(rows.tenant).await.unwrap().unwrap();
    assert_eq!(kept.lease_until_ms, 0, "the lease is given back");
}

#[test]
fn starts_are_counted_over_a_day() {
    let mut making = Making::start("m".to_string(), None, NOW);
    for i in 1..STARTS_PER_DAY {
        making = Making::start(
            "m".to_string(),
            Some(&making),
            NOW + i64::try_from(i).unwrap(),
        );
    }
    assert!(!making.may_start(NOW + 10));
    assert!(making.may_start(NOW + DAY_MS + 10));
    let next = Making::start("m".to_string(), Some(&making), NOW + DAY_MS + 10);
    assert_eq!(next.starts_ms.len(), 1, "older starts are dropped");
}

#[test]
fn each_user_has_one_machine_name() {
    let user = Uuid::now_v7();
    assert_eq!(machine_name(user), machine_name(user));
    assert_ne!(machine_name(user), machine_name(Uuid::now_v7()));
    assert!(machine_name(user).len() <= 63);
}

#[test]
fn the_view_names_the_step_in_words() {
    let making = Making::start("aura-hub-x".to_string(), None, NOW);
    let view = making.view();
    assert_eq!(view["state"], "making");
    assert_eq!(view["step"], "machine");
    assert!(view["step_text"].as_str().unwrap().contains("machine"));
}

#[test]
fn rows_go_in_an_assigned_table() {
    let table = super::CLOUD_HUB_MAKES;
    assert!(aura_db::ASSIGNED.contains(&(table.code(), table.name())));
}

#[tokio::test]
async fn a_hub_is_restored_from_the_published_snapshot_with_its_timer_disarmed() {
    let boxd = boxd_with_releases();
    let rows = Rows::new();
    let made = hubs(&boxd, Arc::new(MemoryMakings::default()))
        .make(&rows.owner(), &release('a'))
        .await
        .unwrap();
    assert_eq!(made.state, MakeState::Ready, "{made:?}");
    assert_eq!(made.sha256, Some("a".repeat(64)));
    assert_eq!(made.build, Some("a".repeat(16)));
    let calls = boxd.calls();
    let restore = format!("BuildMachine {} snapshot:a", made.machine);
    let at = calls.iter().position(|c| *c == restore).expect("restored");
    assert!(
        calls[at + 1].starts_with("RetainClaimed fake:"),
        "{calls:?}"
    );
    assert!(
        !calls.iter().any(|c| c.starts_with("CreateVm")),
        "{calls:?}"
    );
    let job = calls
        .iter()
        .find(|c| c.contains("systemd-run"))
        .expect("the setup job");
    assert!(
        job.contains(&"a".repeat(64)) && !job.contains("curl"),
        "{job}"
    );
}

#[tokio::test]
async fn a_snapshot_boxd_no_longer_has_fails_the_attempt_and_leaves_nothing() {
    let boxd = FakeBoxd::new();
    let rows = Rows::new();
    let made = hubs(&boxd, Arc::new(MemoryMakings::default()))
        .make(&rows.owner(), &release('a'))
        .await
        .unwrap();
    assert_eq!(made.state, MakeState::Failed, "{made:?}");
    assert!(!made.cleanup_pending);
    assert!(boxd.state().machines.is_empty());
}

#[tokio::test]
async fn a_hub_is_made_without_a_boxd_key_of_its_own_and_told_its_machine() {
    let boxd = boxd_with_releases();
    let rows = Rows::new();
    let made = hubs(&boxd, Arc::new(MemoryMakings::default()))
        .make(&rows.owner(), &release('a'))
        .await
        .unwrap();
    assert_eq!(made.state, MakeState::Ready, "{made:?}");
    let state = boxd.state();
    let key_calls: Vec<_> = state
        .calls
        .iter()
        .filter(|call| call.contains("ApiKey") || call.contains("key-file"))
        .collect();
    assert!(key_calls.is_empty(), "{key_calls:?}");
    let told = state
        .stdins
        .iter()
        .find(|(command, _)| command.ends_with("cloud-setup machine-file"))
        .map(|(_, stdin)| String::from_utf8_lossy(stdin).into_owned());
    assert_eq!(told, Some(format!("{}\n", made.machine)));
}
