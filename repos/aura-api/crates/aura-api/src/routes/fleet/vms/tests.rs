//! What `/v1/cloud/vms` keeps after B9, over a fake boxd: the machines the
//! retired one-request path made (legacy rows: an `account_vms` row and no
//! launch record) are still read, put to sleep, woken and destroyed.
mod plans;
mod recovery_tests;
mod refusals;
mod retired;

use super::*;
use crate::cloud_hubs::{fake::FakeBoxd, BoxdError, MemoryMakings};
use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::Duration;

fn tenant() -> aura_db::Tenant {
    aura_db::Tenant {
        org_id: aura_db::Uuid::nil(),
        user_id: aura_db::Uuid::nil(),
    }
}

/// The generation the retired path reserved the legacy row under.
fn generation() -> String {
    "e".repeat(64)
}

struct Fixture {
    boxd: FakeBoxd,
    hubs: CloudHubs,
    account: Account,
}

impl Fixture {
    fn new() -> Self {
        let boxd = FakeBoxd::new();
        let makings = Arc::new(MemoryMakings::default());
        let hubs = CloudHubs {
            slots: None,
            releases: None,
            recovery: Default::default(),
            vm_accounts: Default::default(),
            coordinator_slots: false,
            boxd: Arc::new(boxd.clone()),
            makings: makings.clone(),
            launches: Arc::new(crate::launches::MakingsLaunches::new(makings)),
            api_origin: "https://test.invalid".into(),
            clock: Arc::new(|| 0),
            budget: Duration::from_secs(5),
        };
        Self {
            boxd,
            hubs,
            account: owner(),
        }
    }

    /// The labels the retired path gave the account's primary machine.
    fn labels(&self) -> BTreeMap<String, String> {
        [
            (LABEL_USER, self.account.user.as_str()),
            (LABEL_ROLE, "agent"),
            ("aura.managed", "image-v1"),
            ("aura.owner", &self.account.owner),
            ("aura.install", "desktop"),
            ("aura.agent", &"d".repeat(64)),
            ("aura.release", &"c".repeat(64)),
            (GENERATION, &generation()),
        ]
        .into_iter()
        .map(|(key, value)| (key.to_owned(), value.to_owned()))
        .collect()
    }

    /// Seed a legacy row: the running machine with `labels` and its
    /// reservation, as the retired path left them.
    async fn legacy(&self, labels: BTreeMap<String, String>) -> NewHubVm {
        let name = self.account.name.clone();
        let mut vm = FakeBoxd::holder(&name);
        vm.labels = labels.clone();
        self.boxd.put_machine(vm);
        let makings = &self.hubs.makings;
        assert!(makings
            .reserve_vm(tenant(), &name, &generation())
            .await
            .unwrap());
        NewHubVm {
            name,
            size: "2x8".into(),
            labels,
        }
    }

    /// `action` on the machine `name`, as `/vms` dispatches it.
    async fn run(&self, action: &str) -> Result<Value, Error> {
        let request = json!({"action": action, "name": self.account.name});
        let request = serde_json::from_value(request).unwrap();
        let mut diagnostic = Diagnostic::default();
        lifecycle::named(&self.hubs, tenant(), owner(), request, &mut diagnostic).await
    }

    async fn reservation(&self) -> Option<(String, String)> {
        self.hubs.makings.account_vm(tenant()).await.unwrap()
    }
}

fn owner() -> Account {
    Account::new(tenant().user_id.to_string(), "subject")
}

#[tokio::test]
async fn a_legacy_row_is_read_slept_woken_listed_and_destroyed() {
    let f = Fixture::new();
    f.legacy(f.labels()).await;
    let got = f.run("get").await.unwrap();
    assert_eq!(got["machines"][0]["name"], f.account.name);
    f.run("hibernate").await.unwrap();
    assert_eq!(f.boxd.calls().last().unwrap(), "HibernateVm fake:1");
    f.run("wake").await.unwrap();
    assert_eq!(f.boxd.calls().last().unwrap(), "StartVm fake:1");
    let listed = account_inventory(&f.hubs, tenant(), "subject")
        .await
        .unwrap();
    assert_eq!(listed.len(), 1);
    assert_eq!(listed[0]["name"], f.account.name);
    assert_eq!(f.run("destroy").await.unwrap(), json!({"machines":[]}));
    assert_eq!(f.boxd.calls().last().unwrap(), "DestroyVm fake:1");
    assert!(f.boxd.state().machines.is_empty());
    assert!(f.reservation().await.is_none(), "destroy releases the row");
}

#[tokio::test]
async fn destroy_requires_matching_owner_and_deletes_by_instance_id() {
    let f = Fixture::new();
    f.legacy(f.labels()).await;
    let set_owner = |owner: &str| {
        f.boxd
            .state()
            .machines
            .get_mut(&f.account.name)
            .unwrap()
            .labels
            .insert("aura.owner".into(), owner.into());
    };
    set_owner("other");
    assert!(matches!(f.run("destroy").await, Err(Error::Fleet)));
    assert!(f.boxd.state().machines.contains_key(&f.account.name));
    assert!(f.reservation().await.is_some());
    set_owner(&f.account.owner);
    assert_eq!(f.run("destroy").await.unwrap(), json!({"machines":[]}));
    assert_eq!(f.boxd.calls().last().unwrap(), "DestroyVm fake:1");
    assert!(f.boxd.state().machines.is_empty());
}

#[tokio::test]
async fn destroy_removes_the_plan_secret_and_holds_the_row_if_that_fails() {
    for fails in [true, false] {
        let f = Fixture::new();
        let mut labels = f.labels();
        labels.insert("aura.plan".into(), "chatgpt".into());
        labels.insert("aura.plan_binding".into(), "b".repeat(64));
        f.legacy(labels).await;
        let op = "RemovePlanSecret";
        if fails {
            f.boxd.fail_next(op, BoxdError::PermissionDenied { op });
        }
        let result = f.run("destroy").await;
        let calls = f.boxd.calls();
        assert!(calls.contains(&"DestroyVm fake:1".to_owned()));
        assert!(calls.last().unwrap().starts_with("RemovePlanSecret "));
        assert_eq!(result.is_err(), fails);
        // The row is released only once nothing of the machine is left.
        assert_eq!(f.reservation().await.is_some(), fails);
    }
}

#[tokio::test]
async fn a_machine_without_a_row_is_only_read() {
    let f = Fixture::new();
    let mut vm = FakeBoxd::holder(&f.account.name);
    let mut labels = f.labels();
    labels.remove(GENERATION);
    vm.labels = labels;
    f.boxd.put_machine(vm);
    assert_eq!(
        f.run("get").await.unwrap()["machines"][0]["name"],
        f.account.name
    );
    for action in ["wake", "hibernate", "destroy"] {
        assert!(matches!(f.run(action).await, Err(Error::Fleet)), "{action}");
    }
    assert!(f
        .boxd
        .calls()
        .iter()
        .all(|call| !call.starts_with("DestroyVm")));
    assert!(f.boxd.state().machines.contains_key(&f.account.name));
}
