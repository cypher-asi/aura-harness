use super::*;
use crate::fake::FakeProvider;
use zeroize::Zeroizing;

/// A vault of host-bound entries, by name: value and entry.
#[derive(Default)]
struct FakeVault {
    entries: Mutex<BTreeMap<String, (String, DeliveryEntry)>>,
    undelivered: Mutex<Vec<String>>,
}

impl FakeVault {
    fn put(&self, name: &str, value: &str, access: Access) {
        let entry = DeliveryEntry {
            name: name.to_string(),
            env: "RENDER_TRANSFER".to_string(),
            hosts: vec!["render.x.io".to_string()],
            fingerprint: format!("fp-{value}"),
            access,
        };
        (self.entries.lock()).insert(name.to_string(), (value.to_string(), entry));
    }
}

impl VaultDeliveries for FakeVault {
    fn host_bound(&self) -> Result<Vec<DeliveryEntry>, String> {
        Ok(self
            .entries
            .lock()
            .values()
            .map(|(_, e)| e.clone())
            .collect())
    }

    fn value(&self, name: &str) -> Result<Zeroizing<String>, String> {
        (self.entries.lock().get(name))
            .map(|(value, _)| Zeroizing::new(value.clone()))
            .ok_or_else(|| format!("no {name}"))
    }

    fn undelivered(&self, name: &str) {
        self.undelivered.lock().push(name.to_string());
    }
}

fn alice() -> Owner {
    Owner::Zos {
        user_id: "alice".into(),
    }
}

fn only(agent: &str) -> Access {
    Access::Only {
        agents: vec![agent.to_string()],
        channels: Vec::new(),
    }
}

fn sync() -> (EntrySync, FakeProvider, Arc<FakeVault>) {
    let provider = FakeProvider::new();
    let vault = Arc::new(FakeVault::default());
    let sync = EntrySync::new(Arc::new(provider.clone()), vault.clone(), "inst01");
    (sync, provider, vault)
}

#[tokio::test]
async fn an_allowed_agent_gets_the_entry_bound_to_its_hosts_in_headers_only() {
    let (sync, provider, vault) = sync();
    vault.put("render.transfer", "rt_secret_1", only("a1"));
    assert!(sync.ensure(&alice(), "b2").await.is_empty(), "not b2's");
    let envs = sync.ensure(&alice(), "a1").await;
    assert_eq!(envs.len(), 1);
    assert_eq!(envs[0].env, "RENDER_TRANSFER");
    assert!(names::is_vault_secret_of(
        &envs[0].secret,
        &names::owner_tag(&alice())
    ));
    let set = provider.secrets()[&envs[0].secret].clone();
    assert_eq!(set.value.as_str(), "rt_secret_1");
    assert_eq!(set.domains, ["render.x.io"]);
    assert_eq!(set.replace_in, ["headers"]);
    let shown = format!("{set:?} {envs:?} {sync:?}");
    assert!(!shown.contains("rt_secret_1"), "{shown}");
}

#[tokio::test]
async fn a_rotation_rewrites_the_secret_once_and_a_delete_removes_it() {
    let (sync, provider, vault) = sync();
    vault.put("render.transfer", "rt_1", Access::AllAgents);
    let secret = sync.ensure(&alice(), "a1").await[0].secret.clone();
    sync.tick().await;
    assert_eq!(
        provider.calls_matching("SetSecret").len(),
        1,
        "unchanged: no write"
    );
    vault.put("render.transfer", "rt_2", Access::AllAgents);
    sync.tick().await;
    assert_eq!(provider.secret_value(&secret).as_deref(), Some("rt_2"));
    assert_eq!(provider.calls_matching("SetSecret").len(), 2);
    vault.entries.lock().clear();
    sync.tick().await;
    assert!(!provider.secrets().contains_key(&secret));
    assert_eq!(*vault.undelivered.lock(), ["render.transfer"]);
    assert!(sync.failing().is_empty());
}

#[test]
fn vault_secrets_never_pass_for_plan_secrets() {
    let tag = names::owner_tag(&alice());
    let name = names::vault_secret(&tag, "inst01", "MY_CLAUDE");
    assert!(names::is_vault_secret_of(&name, &tag));
    assert!(!names::is_plan_secret_of(&name, &tag));
}
