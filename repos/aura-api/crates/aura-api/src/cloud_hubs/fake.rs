//! [`FakeBoxd`]: boxd in memory, for tests, as aura-api's `member` key
//! sees it: its account's own machines (private or shared) and the org's
//! shared ones, never another account's private machines
//! ([`FakeBoxd::put_foreign_machine`]). It answers the hub's commands as
//! a healthy hub's build would and records every call.

use super::boxd::{
    validate_runner, validate_runner_secret, Boxd, BoxdError, Capture, ExecOut, ManagedPlan,
    NewHubVm, Vm, VmStatus,
};
use crate::hub_auth::Jwk;
use async_trait::async_trait;
use ed25519_dalek::SigningKey;
use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

mod plan;

#[cfg(test)]
type GuestExec = dyn Fn(&str, &[u8], Duration) -> ExecOut + Send + Sync;

/// What the fake holds, shared by every key's view of it.
#[derive(Default)]
pub struct FakeState {
    /// Substitute only guest execution, keeping the provider checks and call trace.
    #[cfg(test)]
    pub(crate) guest_exec: Option<Arc<GuestExec>>,
    /// Optional public JWK of the disposable test hub.
    pub public_key: Option<String>,
    pub machines: BTreeMap<String, Vm>,
    /// Secret names only; the fake never retains their values.
    pub runner_secrets: BTreeSet<String>,
    plan: plan::State,
    /// Snapshot and attached secret name by runner name.
    pub runner_specs: BTreeMap<String, (String, String)>,
    /// Captures keyed by immutable snapshot ID.
    pub captures: BTreeMap<String, Capture>,
    /// Simulate a guest rejecting the binary digest.
    pub digest_failure: bool,
    /// Override the next model-only acknowledgement to simulate a stale listener.
    pub next_model_ack: Option<u64>,
    instance_ids: BTreeMap<String, String>,
    next_id: u64,
    /// Machines private to another boxd account: boxd refuses them to
    /// this key.
    pub foreign: BTreeSet<String>,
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
    /// Number of instance reads to return without a routable domain.
    pub pending_domain_reads: usize,
    /// Drop the next receipt after committing the create.
    pub lose_create_reply: bool,
    /// Optional simulated node claim reply.
    pub claim_reply: Option<String>,
    /// Managed loopback response for disposable queue tests.
    pub queue_reply: Option<String>,
    /// Private publisher's current build in disposable tests.
    pub main_release: Option<String>,
    /// A new machine starts in this status (else running).
    pub boots: Option<VmStatus>,
}

mod state;

/// boxd in memory, as aura-api's key.
#[derive(Clone)]
pub struct FakeBoxd {
    state: Arc<Mutex<FakeState>>,
}

impl Default for FakeBoxd {
    fn default() -> Self {
        Self::new()
    }
}

impl FakeBoxd {
    /// An empty boxd, as aura-api's key.
    #[must_use]
    pub fn new() -> Self {
        Self {
            state: Arc::new(Mutex::new(FakeState::default())),
        }
    }

    /// What it holds.
    pub fn state(&self) -> MutexGuard<'_, FakeState> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Put `vm` in boxd as it is (a build holder, another user's hub),
    /// as a machine of aura-api's account or a shared one of the org.
    pub fn put_machine(&self, vm: Vm) {
        self.state().insert(vm);
    }

    /// Put `vm` in boxd as a machine private to another boxd account,
    /// which boxd refuses to aura-api's key.
    pub fn put_foreign_machine(&self, vm: Vm) {
        let mut state = self.state();
        state.foreign.insert(vm.name.clone());
        state.insert(vm);
    }

    /// A build provider of aura-api's account, private (as a desktop
    /// makes it) and running, called `name`.
    #[must_use]
    pub fn holder(name: &str) -> Vm {
        Vm {
            name: name.to_string(),
            status: VmStatus::Running,
            isolated: true,
            shared: false,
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
        state.calls.push(format!("{op} {what}"));
        match state.failures.get_mut(op).and_then(VecDeque::pop_front) {
            Some(error) => Err(error),
            None => Ok(()),
        }
    }

    /// Whether this key reaches `vm`: all but another account's private
    /// machines.
    fn reaches(state: &FakeState, vm: &Vm) -> bool {
        vm.shared || !state.foreign.contains(&vm.name)
    }

    fn receipt(state: &FakeState) -> Option<String> {
        state
            .stdins
            .iter()
            .rev()
            .find(|(cmd, _)| cmd.contains("cat > /var/lib/aura/runner.receipt"))
            .map(|(_, input)| String::from_utf8_lossy(input).into_owned())
    }

    fn answer(&self, machine: &str, command: &str, stdin: Option<Vec<u8>>) -> ExecOut {
        let mut state = self.state();
        if let Some(stdin) = stdin {
            if command.ends_with("node claim --stdin --model-only") {
                let revision = serde_json::from_slice::<serde_json::Value>(&stdin)
                    .ok()
                    .and_then(|input| input.get("revision").cloned());
                state.stdins.push((command.to_string(), stdin));
                let revision = state.next_model_ack.take().map(Into::into).or(revision);
                return ExecOut {
                    exit_code: i32::from(revision.is_none()),
                    stdout: serde_json::json!({"revision": revision})
                        .to_string()
                        .into_bytes(),
                    stderr: vec![],
                };
            }
            state.stdins.push((command.to_string(), stdin));
        }
        if state.digest_failure && command.contains("sha256sum -c") {
            return ExecOut {
                exit_code: 1,
                stdout: vec![],
                stderr: vec![],
            };
        }
        drop(state);
        self.reply(machine, command)
    }

    fn reply(&self, machine: &str, command: &str) -> ExecOut {
        let mut state = self.state();
        let ok = |out: &str| ExecOut {
            exit_code: 0,
            stdout: out.as_bytes().to_vec(),
            stderr: Vec::new(),
        };
        if command.ends_with("node claim --stdin") {
            let reply = state.claim_reply.as_deref().unwrap_or_default();
            return ok(&reply.replace("{machine}", state.resolve(machine)));
        }
        if command == "cat /home/boxd/aura-builds/main-v1.json" {
            return ok(state.main_release.as_deref().unwrap_or_default());
        }
        if command.ends_with("/v1/queue/managed") {
            return ok(state.queue_reply.as_deref().unwrap_or_default());
        }
        if command == "cat /var/lib/aura/runner.receipt" {
            return ok(&Self::receipt(&state).unwrap_or_default());
        }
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
            if let Some(key) = &state.public_key {
                return ok(&format!(r#"{{"jwk":{key}}}"#));
            }
            let key = SigningKey::from_bytes(&[9; 32]).verifying_key();
            let jwk = serde_json::json!({ "jwk": Jwk::of(&key), "jkt": "x" });
            return ok(&jwk.to_string());
        }
        ok("")
    }
}

#[async_trait]
impl Boxd for FakeBoxd {
    async fn get(&self, name: &str) -> Result<Option<Vm>, BoxdError> {
        self.call("GetVm", name)?;
        let state = self.state();
        match state.machines.get(state.resolve(name)) {
            Some(vm) if Self::reaches(&state, vm) => Ok(Some(vm.clone())),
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
            .filter(|vm| Self::reaches(&state, vm))
            .filter(|vm| labels.iter().all(|(k, v)| vm.has_label(k, v)))
            .cloned()
            .collect())
    }

    async fn create(&self, vm: &NewHubVm) -> Result<Vm, BoxdError> {
        self.call("CreateVm", &vm.name)?;
        self.state().create(vm).map(|(made, _)| made)
    }

    async fn pin_node_port(&self, id: &str) -> Result<(), BoxdError> {
        self.call("SetProxyPort", id)
    }

    async fn disable_node_challenge(&self, id: &str) -> Result<(), BoxdError> {
        self.call("SetBotProtection", id)
    }

    async fn retain_claimed(&self, id: &str) -> Result<(), BoxdError> {
        self.state().plan.fresh.remove(id);
        self.call("RetainClaimed", id)?;
        self.state().plan.pending.remove(id);
        Ok(())
    }

    async fn build_machine(
        &self,
        vm: &NewHubVm,
        snapshot: Option<&Capture>,
    ) -> Result<(Vm, String), BoxdError> {
        self.call(
            "BuildMachine",
            &format!("{} {}", vm.name, snapshot.map_or("blank", |pin| &pin.id)),
        )?;
        let mut state = self.state();
        if let Some(pin) = snapshot {
            if !state.captures.contains_key(&pin.id) {
                return Err(BoxdError::NotFound { op: "CreateVm" });
            }
        }
        let made = state.create(vm)?;
        if snapshot.is_some() {
            state.plan.pending.insert(made.1.clone());
        }
        if std::mem::take(&mut state.lose_create_reply) {
            return Err(BoxdError::Failed {
                op: "BuildMachine",
                why: "lost receipt".into(),
            });
        }
        if snapshot.is_some() {
            state.plan.fresh.insert(made.1.clone());
        }
        Ok(made)
    }

    async fn capture(&self, id: &str, name: &str) -> Result<Capture, BoxdError> {
        self.call("CreateSnapshot", &format!("{id} {name}"))?;
        let mut state = self.state();
        if state.instance_ids.get(name).map(String::as_str) != Some(id) {
            return Err(BoxdError::NotFound {
                op: "CreateSnapshot",
            });
        }
        let pin = Capture {
            id: format!("snapshot:{}", state.captures.len() + 1),
            name: name.into(),
            version: 1,
        };
        state.captures.insert(pin.id.clone(), pin.clone());
        Ok(pin)
    }

    async fn ready(&self, pin: &Capture) -> Result<bool, BoxdError> {
        self.call("GetSnapshot", &pin.id)?;
        if pin.version == 1 && self.state().captures.get(&pin.id) == Some(pin) {
            Ok(true)
        } else {
            Err(BoxdError::Failed {
                op: "GetSnapshot",
                why: "capture unavailable or replaced".into(),
            })
        }
    }

    async fn create_runner(
        &self,
        vm: &NewHubVm,
        secret: &str,
        snapshot: &str,
    ) -> Result<(Vm, String), BoxdError> {
        validate_runner(vm, secret, snapshot)?;
        self.call("CreateVm", &vm.name)?;
        let mut state = self.state();
        if !state.runner_secrets.contains(secret) {
            return Err(BoxdError::NotFound { op: "CreateVm" });
        }
        let made = state.create(vm)?;
        state
            .runner_specs
            .insert(vm.name.clone(), (snapshot.into(), secret.into()));
        Ok(made)
    }

    async fn runner_instance(&self, name: &str) -> Result<(Vm, String), BoxdError> {
        self.call("GetVm", name)?;
        let mut state = self.state();
        let name = state.resolve(name);
        let missing = BoxdError::NotFound { op: "GetVm" };
        let vm = state.machines.get(name).ok_or_else(|| missing.clone())?;
        if !Self::reaches(&state, vm) {
            return Err(BoxdError::PermissionDenied { op: "GetVm" });
        }
        let id = state.instance_ids.get(name).ok_or(missing)?;
        let (mut vm, id) = (vm.clone(), id.clone());
        if state.pending_domain_reads > 0 {
            state.pending_domain_reads -= 1;
            vm.domain.clear();
        }
        Ok((vm, id))
    }

    async fn set_runner_secret(&self, secret: &str, value: &str) -> Result<(), BoxdError> {
        validate_runner_secret(secret, value)?;
        self.call("SetVar", secret)
            .map_err(BoxdError::redact_secret)?;
        self.state().runner_secrets.insert(secret.to_string());
        Ok(())
    }

    async fn set_plan_secret(
        &self,
        _plan: ManagedPlan,
        name: &str,
        value: &str,
    ) -> Result<(), BoxdError> {
        self.write_plan(name, value)
    }

    async fn attach_plan_secret(&self, id: &str, name: &str) -> Result<(), BoxdError> {
        self.attach_plan(id, name)
    }

    async fn switch_plan(
        &self,
        id: &str,
        expected: &BTreeMap<String, String>,
        labels: &BTreeMap<String, String>,
        old: Option<&str>,
        new: Option<&str>,
    ) -> Result<(), BoxdError> {
        self.replace_plan(id, expected, labels, old, new)
    }

    async fn remove_plan_secret(&self, name: &str) -> Result<(), BoxdError> {
        self.remove_plan(name)
    }

    async fn start(&self, name: &str) -> Result<(), BoxdError> {
        self.call("StartVm", name)?;
        let mut state = self.state();
        let target = state.resolve(name).to_owned();
        if let Some(vm) = state.machines.get_mut(&target) {
            vm.status = VmStatus::Running;
        }
        Ok(())
    }

    async fn hibernate(&self, name: &str) -> Result<(), BoxdError> {
        self.call("HibernateVm", name)?;
        let mut state = self.state();
        let target = state.resolve(name).to_owned();
        match state.machines.get_mut(&target) {
            Some(vm) => {
                vm.status = VmStatus::Stopped;
                Ok(())
            }
            None => Err(BoxdError::NotFound { op: "HibernateVm" }),
        }
    }

    async fn destroy(&self, name: &str) -> Result<(), BoxdError> {
        self.call("DestroyVm", name)?;
        let mut state = self.state();
        let name = state.resolve(name).to_string();
        state.machines.remove(&name);
        if let Some(id) = state.instance_ids.remove(&name) {
            state.plan.fresh.remove(&id);
            state.plan.pending.remove(&id);
            state.plan.attached.remove(&id);
        }
        state.runner_specs.remove(&name);
        state.foreign.remove(&name);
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
            match state.machines.get(state.resolve(name)) {
                Some(vm) if Self::reaches(&state, vm) => {}
                Some(_) => return Err(BoxdError::PermissionDenied { op: "Exec" }),
                None => return Err(BoxdError::NotFound { op: "Exec" }),
            }
        }
        #[cfg(test)]
        {
            let guest = self.state().guest_exec.clone();
            if let Some(exec) = guest {
                let command = command.to_owned();
                return Ok(tokio::task::spawn_blocking(move || {
                    exec(&command, stdin.as_deref().unwrap_or_default(), _timeout)
                })
                .await
                .expect("local guest execution"));
            }
        }
        Ok(self.answer(name, command, stdin))
    }
}
