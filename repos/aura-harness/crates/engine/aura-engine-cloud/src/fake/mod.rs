//! An in-memory [`VmProvider`](crate::VmProvider) for tests of the fleet
//! and the hub. It keeps machines and snapshots in maps, logs every call,
//! and answers `exec` through a handler the test sets.

mod api_keys;
mod create;
mod provider;
mod proxy;
mod roster;
#[cfg(test)]
mod tests;

use std::collections::{BTreeMap, HashMap};
use std::sync::Arc;

use aura_config::MachineSize;
use aura_core_types::VmUsage;
use parking_lot::Mutex;

use crate::error::{CloudError, CloudResult};
use crate::provider::{ExecOutput, HostSecret, MachineInfo, MachineStatus, SnapshotInfo};

pub use roster::FAKE_CALLER;

/// Answers an `exec`: machine name, command and stdin to output.
pub type ExecHandler = Arc<dyn Fn(&str, &str, Option<&[u8]>) -> ExecOutput + Send + Sync>;

#[derive(Default)]
struct State {
    node_domain: Option<String>,
    machines: BTreeMap<String, MachineInfo>,
    snapshots: HashMap<String, SnapshotInfo>,
    files: HashMap<(String, String), Vec<u8>>,
    usage: HashMap<String, VmUsage>,
    /// Names of destroyed machines by id: usage stays readable by id.
    retired: HashMap<String, String>,
    calls: Vec<String>,
    secrets: BTreeMap<String, HostSecret>,
    /// The secret names each machine was given, by machine name.
    machine_secrets: HashMap<String, Vec<String>>,
    next_id: u64,
    max_machines: u32,
    largest_size: Option<MachineSize>,
    /// What `machine_sizes` answers; else the ladder to `largest_size`.
    offer: Option<crate::sizes::SizeOffer>,
    /// Sizes boxd quietly makes smaller: requested size to the one given.
    shrinks: BTreeMap<MachineSize, MachineSize>,
    deny_usage: bool,
    /// How many `get`s a new machine stays `Creating` for, by name: an
    /// `exec` before then fails as boxd's does ([`FakeProvider::boot_slowly`])
    booting: HashMap<String, u32>,
    /// How many `get`s new machines boot for
    boot_gets: u32,
    /// How many more `get`s answer a new machine as not found, by name
    /// ([`FakeProvider::appear_slowly`])
    unseen: HashMap<String, u32>,
    /// How many `get`s new machines are not found for
    unseen_gets: u32,
    /// Where each machine's domain points, by name; unlisted, unpinned
    /// on the node.
    proxy_ports: HashMap<String, crate::proxy_port::ProxyPort>,
    /// Each machine's named proxies, name to port, by machine name.
    named_proxies: HashMap<String, BTreeMap<String, u16>>,
    /// Whether pinning a domain fails ([`FakeProvider::refuse_proxy_pins`]).
    refuse_pins: bool,
    /// Calls that fail, by op name ([`FakeProvider::refuse`]).
    refused: std::collections::HashSet<String>,
    #[cfg(test)]
    timeout_next_get: bool,
    /// Machines `get` answers `PermissionDenied` for, as aura-api's
    /// managed fleet does outside the user's roster
    /// ([`FakeProvider::deny_machine`]).
    denied: std::collections::HashSet<String>,
    /// How long each upload takes ([`FakeProvider::upload_slowly`]).
    upload_time: Option<std::time::Duration>,
    /// Uploads under way.
    uploading: usize,
    /// The most uploads that were under way at once.
    most_uploading: usize,
    /// The region new machines are made in and unlocated machines are
    /// looked up in ([`FakeProvider::set_region`]); `""`, the home one.
    region: String,
    /// Where the client asks for each machine, by name or id: where it
    /// was made, seen or located.
    located: HashMap<String, String>,
    /// Whether the key reaches only the org's shared machines, as an
    /// `org`-kind key does ([`FakeProvider::reach_only_shared`]).
    reach_only_shared: bool,
    /// boxd API keys, by id ([`FakeProvider::add_api_key`]).
    api_keys: BTreeMap<String, api_keys::FakeKey>,
    /// Whether minting makes `member` keys whatever kind is asked for
    /// ([`FakeProvider::mint_member_keys`]).
    mint_member_keys: bool,
    /// The org's members ([`FakeProvider::add_member`]).
    members: Vec<crate::roster::OrgMember>,
}

impl State {
    /// Whether a key reaches `info`: an `org`-kind one (`org_key`, or the
    /// whole fake answering as one) reaches only shared machines.
    const fn reaches(&self, info: &MachineInfo, org_key: bool) -> bool {
        !(self.reach_only_shared || org_key) || info.shared
    }

    /// The name of `machine` (a name or id), when a key of that kind
    /// reaches it.
    fn find_reached(&self, machine: &str, org_key: bool) -> Option<String> {
        let info = self
            .machines
            .get(machine)
            .or_else(|| self.machines.values().find(|info| info.id == machine))?;
        self.reaches(info, org_key).then(|| info.name.clone())
    }

    fn retire(&mut self, name: &str) {
        if let Some(info) = self.machines.remove(name) {
            self.retired.insert(info.id, info.name);
        }
        self.files.retain(|(owner, _), _| owner != name);
        self.named_proxies.remove(name);
    }

    /// Check the managed generation under the same lock that retires it, so
    /// reusing a name cannot turn a stale cancellation into a successful one.
    fn cancel_generation(
        &mut self,
        name: &str,
        generation: &str,
        org_key: bool,
    ) -> CloudResult<()> {
        self.calls
            .push(format!("CancelGeneration({name}, {generation})"));
        let matches = self.machines.get(name).is_some_and(|info| {
            self.reaches(info, org_key)
                && info
                    .labels
                    .get("aura.generation")
                    .is_some_and(|label| label == generation)
        });
        if !matches
            || !crate::build_cache::is_sha256(generation)
            || self.denied.contains(name)
            || self.refused.contains("CancelGeneration")
        {
            return Err(CloudError::BadState {
                machine: name.into(),
                state: "generation cancellation not acknowledged".into(),
                op: "CancelGeneration",
            });
        }
        self.retire(name);
        Ok(())
    }

    /// Ask for `info` where it lives from now on, as boxd's client does
    /// once it has seen a machine.
    fn locate_seen(&mut self, info: &MachineInfo) {
        self.located.insert(info.id.clone(), info.region.clone());
        self.located.insert(info.name.clone(), info.region.clone());
    }

    /// The region a lookup of `machine` goes to.
    fn asked_region(&self, machine: &str) -> &str {
        self.located.get(machine).unwrap_or(&self.region)
    }
}

/// The fake.
#[derive(Clone)]
pub struct FakeProvider {
    state: Arc<Mutex<State>>,
    exec: Arc<Mutex<Option<ExecHandler>>>,
    /// Whether this handle acts with an `org`-kind key
    /// ([`FakeProvider::with_key`]).
    org_key: bool,
}

impl Default for FakeProvider {
    fn default() -> Self {
        Self::new()
    }
}

impl FakeProvider {
    /// The value of secret `name`, if set.
    #[must_use]
    pub fn secret_value(&self, name: &str) -> Option<String> {
        self.state
            .lock()
            .secrets
            .get(name)
            .map(|secret| secret.value.as_str().to_string())
    }

    /// Every secret set, by name.
    #[must_use]
    pub fn secrets(&self) -> BTreeMap<String, HostSecret> {
        self.state.lock().secrets.clone()
    }

    /// The secret names machine `name` was given.
    #[must_use]
    pub fn machine_secrets(&self, name: &str) -> Vec<String> {
        self.state
            .lock()
            .machine_secrets
            .get(name)
            .cloned()
            .unwrap_or_default()
    }

    /// An empty fake with room for 50 machines and every size.
    #[must_use]
    pub fn new() -> Self {
        let state = State {
            max_machines: 50,
            ..State::default()
        };
        Self {
            state: Arc::new(Mutex::new(state)),
            exec: Arc::new(Mutex::new(None)),
            org_key: false,
        }
    }

    /// Answer `exec` with `handler` (default: exit 0, no output).
    pub fn on_exec(&self, handler: ExecHandler) {
        *self.exec.lock() = Some(handler);
    }

    /// The handler `exec` answers with now, if one was set.
    #[must_use]
    pub fn exec_handler(&self) -> Option<ExecHandler> {
        self.exec.lock().clone()
    }

    /// Allow at most `max` machines.
    /// Make machines created from now on stay `Creating` (boxd's
    /// `pending`) for `gets` reads of their state, as a fresh machine can;
    /// an `exec` on one meanwhile fails like boxd's: `wake timed out`.
    pub fn boot_slowly(&self, gets: u32) {
        self.state.lock().boot_gets = gets;
    }

    /// Make `get` answer machines created from now on as not found for
    /// their first `gets` reads, as boxd can a machine it has just made.
    pub fn appear_slowly(&self, gets: u32) {
        self.state.lock().unseen_gets = gets;
    }

    /// Make each upload take `time`, as one over a slow link does.
    pub fn upload_slowly(&self, time: std::time::Duration) {
        self.state.lock().upload_time = Some(time);
    }

    /// The most uploads that were under way at once.
    #[must_use]
    pub fn most_uploads_at_once(&self) -> usize {
        self.state.lock().most_uploading
    }

    pub fn set_machine_limit(&self, max: u32) {
        self.state.lock().max_machines = max;
    }

    /// Refuse sizes above `largest`, as an org quota does.
    /// Answer `machine_sizes` with `offer`.
    pub fn set_offer(&self, offer: crate::sizes::SizeOffer) {
        self.state.lock().offer = Some(offer);
    }

    /// Make a fresh machine asked for at `asked` come up at `given`, as a
    /// provider falling back to a smaller size does.
    pub fn shrink(&self, asked: MachineSize, given: MachineSize) {
        self.state.lock().shrinks.insert(asked, given);
    }

    pub fn set_largest_size(&self, largest: MachineSize) {
        self.state.lock().largest_size = Some(largest);
    }

    /// Answer usage calls with `PERMISSION_DENIED` (a member key).
    pub fn deny_usage(&self) {
        self.state.lock().deny_usage = true;
    }

    /// Set a machine's metered usage.
    pub fn set_usage(&self, machine: &str, usage: VmUsage) {
        self.state.lock().usage.insert(machine.to_string(), usage);
    }

    /// Set a machine's status, as boxd's own timers would.
    pub fn set_status(&self, machine: &str, status: MachineStatus) {
        if let Some(info) = self.state.lock().machines.get_mut(machine) {
            info.status = status;
        }
    }

    /// Set what boxd says of snapshot `name`, as a save in progress or a
    /// failed one would; nothing when it has no such snapshot.
    pub fn set_snapshot_state(&self, name: &str, status: &str, version: u64) {
        if let Some(info) = self.state.lock().snapshots.get_mut(name) {
            info.status = status.to_string();
            info.version = version;
        }
    }

    /// Make every later `op` call (`RenameVm`, `UpdateVmLabels`,
    /// `SetDeleteAfter`, `Hibernate`) fail; `GetVm` times out.
    pub fn refuse(&self, op: &str) {
        self.state.lock().refused.insert(op.to_string());
    }

    /// Let `op` calls succeed again after [`Self::refuse`].
    pub fn allow(&self, op: &str) {
        self.state.lock().refused.remove(op);
    }

    /// Whether `op` calls fail.
    fn refuses(&self, op: &str) -> bool {
        self.state.lock().refused.contains(op)
    }

    #[cfg(test)]
    pub(crate) fn timeout_next_get(&self) {
        self.state.lock().timeout_next_get = true;
    }

    /// Make every later `get` of `machine` answer `PermissionDenied`.
    pub fn deny_machine(&self, machine: &str) {
        self.state.lock().denied.insert(machine.to_string());
    }

    /// Whether `get` of `machine` is denied.
    fn denies(&self, machine: &str) -> bool {
        self.state.lock().denied.contains(machine)
    }

    /// Make machines in `region` from now on, and look up machines this
    /// client hasn't seen there, as boxd's client does with the region
    /// the cloud settings name.
    pub fn set_region(&self, region: &str) {
        region.clone_into(&mut self.state.lock().region);
    }

    /// Forget where each machine was seen, as the client of a restarted
    /// hub has.
    pub fn forget_locations(&self) {
        self.state.lock().located.clear();
    }

    /// Answer as an `org`-kind key (`on`) or a `member` key: an `org`-kind
    /// key reaches only the org's shared machines, so a private one is
    /// not found by any call (not listed, `get` gives `None`, the rest
    /// fail as for an unknown machine), and what it creates is shared.
    pub fn reach_only_shared(&self, on: bool) {
        self.state.lock().reach_only_shared = on;
    }

    /// Route newly created machines to an in-process test node.
    pub fn set_node_domain(&self, domain: String) {
        self.state.lock().node_domain = Some(domain);
    }

    /// Add a machine as if made elsewhere (for orphan sweeps).
    pub fn insert_machine(&self, info: MachineInfo) {
        self.state.lock().machines.insert(info.name.clone(), info);
    }

    /// Every call so far, as `Op(machine)`.
    #[must_use]
    pub fn calls(&self) -> Vec<String> {
        self.state.lock().calls.clone()
    }

    /// Calls whose text starts with `prefix`.
    #[must_use]
    pub fn calls_matching(&self, prefix: &str) -> Vec<String> {
        self.calls()
            .into_iter()
            .filter(|call| call.starts_with(prefix))
            .collect()
    }

    /// A machine by name.
    #[must_use]
    pub fn machine(&self, name: &str) -> Option<MachineInfo> {
        self.state.lock().machines.get(name).cloned()
    }

    /// Names of every machine.
    #[must_use]
    pub fn machine_names(&self) -> Vec<String> {
        self.state.lock().machines.keys().cloned().collect()
    }

    /// Put a file on a machine, as a command run there would.
    pub fn put_file(&self, machine: &str, path: &str, bytes: Vec<u8>) {
        self.state
            .lock()
            .files
            .insert((machine.to_string(), path.to_string()), bytes);
    }

    /// A file uploaded to a machine.
    #[must_use]
    pub fn file(&self, machine: &str, path: &str) -> Option<Vec<u8>> {
        self.state
            .lock()
            .files
            .get(&(machine.to_string(), path.to_string()))
            .cloned()
    }

    fn log(&self, call: String) {
        self.state.lock().calls.push(call);
    }

    /// The name of `machine` (a name or id), when this handle's key
    /// reaches it.
    fn find_in(&self, state: &State, machine: &str) -> Option<String> {
        state.find_reached(machine, self.org_key)
    }

    fn with_machine<T>(
        &self,
        machine: &str,
        f: impl FnOnce(&mut MachineInfo) -> CloudResult<T>,
    ) -> CloudResult<T> {
        let mut state = self.state.lock();
        let name = self
            .find_in(&state, machine)
            .ok_or_else(|| CloudError::NotFound {
                what: "machine",
                name: machine.to_string(),
            })?;
        let info = state
            .machines
            .get_mut(&name)
            .ok_or_else(|| CloudError::NotFound {
                what: "machine",
                name: machine.to_string(),
            })?;
        f(info)
    }
}
