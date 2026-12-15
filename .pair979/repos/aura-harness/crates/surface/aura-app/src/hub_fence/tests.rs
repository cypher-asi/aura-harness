//! The start check against the fake boxd: an `org`-kind key passes, a
//! key that reaches the hub's machine, a missing machine name and an
//! answer boxd can't give each keep the hub from running.

use aura_engine_cloud::api_keys::ApiKeyKind;
use aura_engine_cloud::fake::FakeProvider;
use aura_engine_cloud::provider::{MachineOrigin, NewMachine, VmProvider};

use super::*;

const HUB1: &str = "aura-hub-inst-1";

/// The fake boxd with a private hub machine, and a folder for the files.
struct Hub {
    fake: FakeProvider,
    dir: tempfile::TempDir,
}

impl Hub {
    async fn new() -> Self {
        let fake = FakeProvider::new();
        fake.create(&NewMachine::named(HUB1), &MachineOrigin::Fresh)
            .await
            .expect("the hub's machine");
        Self {
            fake,
            dir: tempfile::tempdir().expect("tempdir"),
        }
    }

    fn key_file(&self) -> std::path::PathBuf {
        self.dir.path().join("boxd.key")
    }

    fn machine_file(&self) -> std::path::PathBuf {
        self.dir.path().join("machine")
    }

    /// Hold a key of `kind`, and know the machine as `machine`.
    fn holds(&self, kind: ApiKeyKind, machine: Option<&str>) {
        let raw = self.fake.add_api_key("aura-hub-inst-1", kind, true);
        std::fs::write(self.key_file(), format!("{raw}\n")).expect("key");
        if let Some(machine) = machine {
            std::fs::write(self.machine_file(), format!("{machine}\n")).expect("machine");
        }
    }

    async fn check(&self) -> Result<OwnFence, String> {
        let (key, machine) = (self.key_file(), self.machine_file());
        let files = HubFiles {
            key: &key,
            machine: &machine,
        };
        check(files, &self.fake).await
    }
}

#[tokio::test]
async fn an_org_key_that_cant_reach_the_hub_lets_it_run() {
    let hub = Hub::new().await;
    hub.holds(ApiKeyKind::Org, Some(HUB1));
    assert_eq!(
        hub.check().await,
        Ok(OwnFence::Fenced {
            machine: HUB1.into()
        })
    );
    for call in [format!("Get({HUB1})"), format!("Exec({HUB1}, true)")] {
        assert!(hub.fake.calls().contains(&call), "{call}");
    }
}

#[tokio::test]
async fn a_key_that_reaches_the_hub_keeps_it_from_running() {
    let hub = Hub::new().await;
    hub.holds(ApiKeyKind::Member, Some(HUB1));
    let why = hub.check().await.expect_err("breach");
    assert!(
        why.contains("reaches its own machine aura-hub-inst-1"),
        "{why}"
    );
    assert!(why.contains("won't run"), "{why}");
    assert!(why.contains("aura cloud activate"), "{why}");
}

#[tokio::test]
async fn a_shared_hub_machine_is_reached_by_an_org_key_and_refused() {
    let hub = Hub::new().await;
    let spec = NewMachine {
        shared: true,
        ..NewMachine::named("aura-hub-shared")
    };
    hub.fake
        .create(&spec, &MachineOrigin::Fresh)
        .await
        .expect("create");
    hub.holds(ApiKeyKind::Org, Some("aura-hub-shared"));
    let why = hub.check().await.expect_err("breach");
    assert!(why.contains("reaches its own machine"), "{why}");
}

#[tokio::test]
async fn no_key_means_nothing_to_check() {
    let hub = Hub::new().await;
    let before = hub.fake.calls().len();
    assert_eq!(hub.check().await, Ok(OwnFence::NoKey));
    std::fs::write(hub.key_file(), " \n").expect("empty key");
    assert_eq!(hub.check().await, Ok(OwnFence::NoKey));
    assert_eq!(hub.fake.calls().len(), before, "no boxd call");
}

#[tokio::test]
async fn a_key_without_the_machines_name_keeps_the_hub_from_running() {
    let hub = Hub::new().await;
    hub.holds(ApiKeyKind::Org, None);
    assert_eq!(hub.check().await, Err(NO_HUB_MACHINE.to_string()));
    std::fs::write(hub.machine_file(), "\n").expect("empty machine");
    assert_eq!(hub.check().await, Err(NO_HUB_MACHINE.to_string()));
}

#[tokio::test]
async fn an_answer_boxd_cant_give_is_not_a_pass() {
    let hub = Hub::new().await;
    hub.holds(ApiKeyKind::Org, Some(HUB1));
    hub.fake.refuse("GetVm");
    let why = hub.check().await.expect_err("unknown");
    assert!(why.contains("couldn't check"), "{why}");
    assert!(why.contains(HUB1), "{why}");
}
