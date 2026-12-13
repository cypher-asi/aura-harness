//! [`FakeBoxd`]: boxd in memory, for tests. It keeps machines and keys,
//! models an `org`-kind key reaching only shared machines (unless told
//! the fence is broken), answers the hub's commands as a healthy hub's
//! build would, and records every call.

use super::boxd::{Boxd, BoxdError, ExecOut, KeyInfo, MintedKey, NewHubVm, Vm, VmStatus};
use crate::config::Secret;
use crate::hub_auth::Jwk;
use async_trait::async_trait;
use ed25519_dalek::SigningKey;
use std::collections::{BTreeMap, VecDeque};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

/// What the fake holds, shared by every key's view of it.
#[derive(Default)]
pub struct FakeState {
    pub machines: BTreeMap<String, Vm>,
    /// Keys by id: (name, secret).
    pub keys: BTreeMap<String, (String, String)>,
    /// Every call, as `op name` (`exec <machine> <command>` for `Exec`).
    pub calls: Vec<String>,
    /// What each `Exec` got on stdin, by command.
    pub stdins: Vec<(String, Vec<u8>)>,
    /// Errors the next calls of an op get, in order.
    pub failures: BTreeMap<&'static str, VecDeque<BoxdError>>,
    /// How many `setup_status` reads say `running` before it ends.
    pub setup_polls: usize,
    /// The setup job's exit status.
    pub setup_exit: i32,
    /// The hub's checks fail with this reason.
    pub checks_fail: Option<String>,
    /// The `org`-kind key reaches private machines too (a broken fence).
    pub fence_broken: bool,
    /// A new machine starts in this status (else running).
    pub boots: Option<VmStatus>,
    next_key: u32,
}

/// boxd in memory, as one key.
#[derive(Clone)]
pub struct FakeBoxd {
    state: Arc<Mutex<FakeState>>,
    /// `None`: the central account's member key; `Some`: an `org`-kind
    /// key's secret.
    org_key: Option<String>,
}

impl Default for FakeBoxd {
    fn default() -> Self {
        Self::new()
    }
}

impl FakeBoxd {
    /// An empty boxd, as the central account's key.
    #[must_use]
    pub fn new() -> Self {
        Self {
            state: Arc::new(Mutex::new(FakeState::default())),
            org_key: None,
        }
    }

    /// What it holds.
    pub fn state(&self) -> MutexGuard<'_, FakeState> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Put `vm` in boxd as it is (a build holder, another user's hub).
    pub fn put_machine(&self, vm: Vm) {
        self.state().machines.insert(vm.name.clone(), vm);
    }

    /// A build provider of Aura's org, shared and running, called `name`.
    #[must_use]
    pub fn holder(name: &str) -> Vm {
        Vm {
            name: name.to_string(),
            status: VmStatus::Running,
            isolated: true,
            shared: true,
            labels: BTreeMap::from([(
                super::boxd::LABEL_ROLE.to_string(),
                super::boxd::ROLE_BUILD_PROVIDER.to_string(),
            )]),
            region: "nyc".to_string(),
            domain: format!("{name}.boxd.sh"),
        }
    }

    /// Make the next call of `op` fail with `error`.
    pub fn fail_next(&self, op: &'static str, error: BoxdError) {
        self.state()
            .failures
            .entry(op)
            .or_default()
            .push_back(error);
    }

    /// The calls made, as `op name`.
    #[must_use]
    pub fn calls(&self) -> Vec<String> {
        self.state().calls.clone()
    }

    fn call(&self, op: &'static str, what: &str) -> Result<(), BoxdError> {
        let mut state = self.state();
        let who = if self.org_key.is_some() {
            " (org key)"
        } else {
            ""
        };
        state.calls.push(format!("{op} {what}{who}"));
        match state.failures.get_mut(op).and_then(VecDeque::pop_front) {
            Some(error) => Err(error),
            None => Ok(()),
        }
    }

    /// Whether this key reaches `vm`: the member key reaches all; an
    /// `org`-kind key only shared ones, unless the fence is broken.
    fn reaches(&self, state: &FakeState, vm: &Vm) -> bool {
        self.org_key.is_none() || vm.shared || state.fence_broken
    }

    fn answer(&self, machine: &str, command: &str, stdin: Option<Vec<u8>>) -> ExecOut {
        let mut state = self.state();
        if let Some(stdin) = stdin {
            state.stdins.push((command.to_string(), stdin));
        }
        let ok = |out: &str| ExecOut {
            exit_code: 0,
            stdout: out.as_bytes().to_vec(),
            stderr: Vec::new(),
        };
        if command.contains("systemd-run") {
            return ok("started\n");
        }
        if command.contains("aura-hub-setup; if") || command.starts_with("d=") {
            if state.setup_polls > 0 {
                state.setup_polls -= 1;
                return ok("running\n");
            }
            return ok(&format!("status={}\ninstalled\n", state.setup_exit));
        }
        if command.ends_with("hub cloud-setup check") {
            return match &state.checks_fail {
                Some(why) => ExecOut {
                    exit_code: 1,
                    stdout: why.as_bytes().to_vec(),
                    stderr: Vec::new(),
                },
                None => ok("ok\n"),
            };
        }
        if command.ends_with(" hub key") {
            let key = SigningKey::from_bytes(&[9; 32]).verifying_key();
            let jwk = serde_json::json!({ "jwk": Jwk::of(&key), "jkt": "x" });
            return ok(&jwk.to_string());
        }
        let _ = machine;
        ok("")
    }
}

#[async_trait]
impl Boxd for FakeBoxd {
    async fn get(&self, name: &str) -> Result<Option<Vm>, BoxdError> {
        self.call("GetVm", name)?;
        let state = self.state();
        match state.machines.get(name) {
            Some(vm) if self.reaches(&state, vm) => Ok(Some(vm.clone())),
            Some(_) => Err(BoxdError::PermissionDenied { op: "GetVm" }),
            None => Ok(None),
        }
    }

    async fn list(&self, labels: &[(&str, &str)]) -> Result<Vec<Vm>, BoxdError> {
        self.call("ListVms", "")?;
        let state = self.state();
        Ok(state
            .machines
            .values()
            .filter(|vm| self.reaches(&state, vm))
            .filter(|vm| labels.iter().all(|(k, v)| vm.has_label(k, v)))
            .cloned()
            .collect())
    }

    async fn create(&self, vm: &NewHubVm) -> Result<Vm, BoxdError> {
        self.call("CreateVm", &vm.name)?;
        let mut state = self.state();
        if state.machines.contains_key(&vm.name) {
            return Err(BoxdError::AlreadyExists { op: "CreateVm" });
        }
        let made = Vm {
            name: vm.name.clone(),
            status: state.boots.clone().unwrap_or(VmStatus::Running),
            isolated: true,
            shared: self.org_key.is_some(),
            labels: vm.labels.clone(),
            region: "nyc".to_string(),
            domain: format!("{}.boxd.sh", vm.name),
        };
        state.machines.insert(vm.name.clone(), made.clone());
        Ok(made)
    }

    async fn start(&self, name: &str) -> Result<(), BoxdError> {
        self.call("StartVm", name)?;
        if let Some(vm) = self.state().machines.get_mut(name) {
            vm.status = VmStatus::Running;
        }
        Ok(())
    }

    async fn hibernate(&self, name: &str) -> Result<(), BoxdError> {
        self.call("HibernateVm", name)?;
        match self.state().machines.get_mut(name) {
            Some(vm) => {
                vm.status = VmStatus::Stopped;
                Ok(())
            }
            None => Err(BoxdError::NotFound { op: "HibernateVm" }),
        }
    }

    async fn destroy(&self, name: &str) -> Result<(), BoxdError> {
        self.call("DestroyVm", name)?;
        self.state().machines.remove(name);
        Ok(())
    }

    async fn exec(
        &self,
        name: &str,
        command: &str,
        stdin: Option<Vec<u8>>,
        _timeout: Duration,
    ) -> Result<ExecOut, BoxdError> {
        self.call("Exec", &format!("{name} {command}"))?;
        {
            let state = self.state();
            match state.machines.get(name) {
                Some(vm) if self.reaches(&state, vm) => {}
                Some(_) => return Err(BoxdError::PermissionDenied { op: "Exec" }),
                None => return Err(BoxdError::NotFound { op: "Exec" }),
            }
        }
        Ok(self.answer(name, command, stdin))
    }

    async fn mint_key(&self, name: &str, _lifetime: Duration) -> Result<MintedKey, BoxdError> {
        self.call("CreateApiKey", name)?;
        let mut state = self.state();
        state.next_key += 1;
        let id = format!("key-{}", state.next_key);
        let secret = format!("bxd_fake_{}", state.next_key);
        state
            .keys
            .insert(id.clone(), (name.to_string(), secret.clone()));
        Ok(MintedKey {
            id,
            secret: Secret::new(secret),
        })
    }

    async fn keys_named(&self, name: &str) -> Result<Vec<KeyInfo>, BoxdError> {
        self.call("ListApiKeys", name)?;
        Ok(self
            .state()
            .keys
            .iter()
            .filter(|(_, (n, _))| n == name)
            .map(|(id, (n, _))| KeyInfo {
                id: id.clone(),
                name: n.clone(),
            })
            .collect())
    }

    async fn delete_key(&self, id: &str) -> Result<(), BoxdError> {
        self.call("DeleteApiKey", id)?;
        self.state().keys.remove(id);
        Ok(())
    }

    fn as_key(&self, key: &Secret) -> Arc<dyn Boxd> {
        Arc::new(Self {
            state: Arc::clone(&self.state),
            org_key: Some(key.expose().to_string()),
        })
    }
}
