use super::boxd::BoxdError;
use super::fake::FakeBoxd;
use super::making::{machine_name, MakeState, Making, Step, DAY_MS, STARTS_PER_DAY};
use super::{CloudBuildSource, CloudHubs, MakeError, Makings, MemoryMakings, Owner, LEASE_MS};
use crate::auth::{Caller, ZosUserId};
use crate::hub_auth::{HubAuth, MemoryHubGrants};
use crate::hubs::MemoryHubs;
use aura_db::{Tenant, Uuid};
use std::sync::Arc;
use std::time::Duration;

const NOW: i64 = 1_800_000_000_000;

/// The build provider the tests' builds are held by.
pub(super) const HOLDER: &str = "aura-builds-test";

/// The cloud build whose sha256 is `sha` repeated, held by [`HOLDER`].
pub(super) fn build(sha: char) -> CloudBuildSource {
    CloudBuildSource {
        build: "0123456789abcdef".to_string(),
        sha256: sha.to_string().repeat(64),
        commit: "c".repeat(40),
        holder: HOLDER.to_string(),
        capability: "d".repeat(64),
    }
}

/// boxd with Aura's build provider [`HOLDER`] in it.
pub(super) fn boxd_with_holder() -> FakeBoxd {
    let boxd = FakeBoxd::new();
    boxd.put_machine(FakeBoxd::holder(HOLDER));
    boxd
}

fn hubs(boxd: &FakeBoxd, makings: Arc<MemoryMakings>) -> CloudHubs {
    CloudHubs {
        boxd: Arc::new(boxd.clone()),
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
    let boxd = boxd_with_holder();
    let makings = Arc::new(MemoryMakings::default());
    let rows = Rows::new();
    let mut held = Making::start(machine_name(rows.tenant.user_id), None, NOW);
    held.lease_until_ms = NOW + LEASE_MS;
    makings.put(rows.tenant, &held).await.unwrap();
    let seen = hubs(&boxd, makings)
        .make(&rows.owner(), &build('a'))
        .await
        .unwrap();
    assert_eq!(seen.step, Step::Machine);
    assert!(boxd.calls().is_empty(), "{:?}", boxd.calls());
}

#[tokio::test]
async fn a_lease_past_its_time_is_taken_over() {
    let boxd = boxd_with_holder();
    let makings = Arc::new(MemoryMakings::default());
    let rows = Rows::new();
    let mut held = Making::start(machine_name(rows.tenant.user_id), None, NOW);
    held.lease_until_ms = NOW - 1;
    makings.put(rows.tenant, &held).await.unwrap();
    let made = hubs(&boxd, Arc::clone(&makings))
        .make(&rows.owner(), &build('a'))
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
async fn a_holder_out_of_the_central_keys_reach_is_refused_saying_it_must_be_shared() {
    let boxd = boxd_with_holder();
    boxd.fail_next("GetVm", BoxdError::PermissionDenied { op: "GetVm" });
    let rows = Rows::new();
    let refused = hubs(&boxd, Arc::new(MemoryMakings::default()))
        .make(&rows.owner(), &build('a'))
        .await;
    let Err(MakeError::BuildRefused(why)) = refused else {
        panic!("expected a refused build, got {refused:?}");
    };
    assert!(why.contains(HOLDER), "{why}");
    assert!(why.contains("shared with Aura's boxd org"), "{why}");
    assert!(!boxd.calls().iter().any(|call| call.starts_with("CreateVm")));
}

#[tokio::test]
async fn a_key_boxd_wont_mint_fails_the_make_naming_why() {
    let boxd = boxd_with_holder();
    boxd.fail_next(
        "CreateApiKey",
        BoxdError::PermissionDenied { op: "CreateApiKey" },
    );
    let rows = Rows::new();
    let made = hubs(&boxd, Arc::new(MemoryMakings::default()))
        .make(&rows.owner(), &build('a'))
        .await
        .unwrap();
    assert_eq!(made.state, MakeState::Failed);
    assert_eq!(made.reason.as_deref(), Some(super::steps::MINT_REFUSED));
}
