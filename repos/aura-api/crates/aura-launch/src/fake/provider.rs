//! [`FakeProvider`]: machines in memory, faults scripted per call kind or
//! per call number, and a log of every call so a test can assert "exactly
//! one create" or "nothing touched VM Y".

use super::node::{NodeHandler, ScriptedNode};
use crate::provider::{
    Enrollment, Fault, NoReceipt, NodeAnswer, NodeClaim, NodeStart, Provider, ProviderError, Vm,
    VmSpec, VmStatus,
};
use crate::record::Snapshot;
use crate::wire::messages::{ProviderOp, ProviderStatus};
use crate::wire::{PlanAccess, PlanChoice};
use async_trait::async_trait;
use std::collections::{BTreeMap, BTreeSet};
use std::sync::{Arc, Mutex, MutexGuard};
use tokio::sync::Notify;

/// Each provider method, for scripting faults and reading the log.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Call {
    Get,
    SnapshotReady,
    Create,
    Health,
    StartNode,
    AttachPlan,
    RemovePlan,
    Claim,
    PinPort,
    Challenge,
    Retain,
    Enroll,
    Hibernate,
    Start,
    Destroy,
}

impl Call {
    const fn op(self) -> ProviderOp {
        match self {
            Self::Get => ProviderOp::GetVm,
            Self::SnapshotReady => ProviderOp::GetSnapshot,
            Self::Create => ProviderOp::CreateVm,
            Self::Health | Self::StartNode | Self::Claim => ProviderOp::Exec,
            Self::AttachPlan => ProviderOp::AttachSecret,
            Self::RemovePlan => ProviderOp::DeleteSecret,
            Self::PinPort => ProviderOp::SetProxyPort,
            Self::Challenge => ProviderOp::SetBrowserChallenge,
            Self::Retain => ProviderOp::RetainVm,
            Self::Enroll => ProviderOp::EnrollRecovery,
            Self::Hibernate => ProviderOp::HibernateVm,
            Self::Start => ProviderOp::StartVm,
            Self::Destroy => ProviderOp::DestroyVm,
        }
    }

    /// Whether the call changes anything.
    #[must_use]
    pub const fn mutates(self) -> bool {
        !matches!(self, Self::Get | Self::SnapshotReady | Self::Health)
    }
}

/// How a scripted call fails.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FakeFault {
    /// Refused with this status; nothing changed.
    Error(ProviderStatus),
    /// No answer; nothing changed.
    Timeout,
    /// It took effect, then the reply was lost.
    LostReply,
    /// It took effect, then never answers: the request is killed while
    /// waiting ([`FakeProvider::stalled`] fires).
    Stall,
}

#[derive(Debug, Clone, Copy)]
enum When {
    Kind(Call, u32),
    Number(usize),
}

/// The fake provider's machines and history.
pub struct State {
    pub vms: BTreeMap<String, Vm>,
    /// Every call, in order: its kind and what it named.
    pub calls: Vec<(Call, String)>,
    pub snapshot_ready: bool,
    /// How many `get`s a new machine answers `Starting` before `Running`.
    pub boot_polls: u32,
    polls_left: BTreeMap<String, u32>,
    faults: Vec<(When, FakeFault)>,
    next_instance: u64,
    pub plan_secrets: BTreeSet<String>,
    pub pinned: BTreeSet<String>,
    pub unchallenged: BTreeSet<String>,
    pub retained: BTreeSet<String>,
    /// Enrollments, by instance; one each however often it runs.
    pub enrolled: BTreeSet<String>,
    /// The member configured for recovery, whose machines get its label.
    pub recovery_member: Option<String>,
}

/// A provider in memory. Clones share state.
#[derive(Clone)]
pub struct FakeProvider {
    state: Arc<Mutex<State>>,
    node: Arc<dyn NodeHandler>,
    stall: Arc<Notify>,
}

impl FakeProvider {
    /// No machines, a ready snapshot, and a [`ScriptedNode`] of `build`.
    #[must_use]
    pub fn new(build: &str) -> (Self, ScriptedNode) {
        let node = ScriptedNode::new(build);
        (Self::with_node(Arc::new(node.clone())), node)
    }

    /// As [`FakeProvider::new`], with `node` answering on every machine.
    #[must_use]
    pub fn with_node(node: Arc<dyn NodeHandler>) -> Self {
        let state = State {
            vms: BTreeMap::new(),
            calls: Vec::new(),
            snapshot_ready: true,
            boot_polls: 0,
            polls_left: BTreeMap::new(),
            faults: Vec::new(),
            next_instance: 1,
            plan_secrets: BTreeSet::new(),
            pinned: BTreeSet::new(),
            unchallenged: BTreeSet::new(),
            retained: BTreeSet::new(),
            enrolled: BTreeSet::new(),
            recovery_member: None,
        };
        Self {
            state: Arc::new(Mutex::new(state)),
            node,
            stall: Arc::new(Notify::new()),
        }
    }

    pub fn state(&self) -> MutexGuard<'_, State> {
        self.state
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    /// Fail the next `times` calls of `call` with `fault`.
    pub fn fail(&self, call: Call, fault: FakeFault, times: u32) {
        self.state().faults.push((When::Kind(call, times), fault));
    }

    /// Fail the call numbered `index` (0-based, counting every call).
    pub fn fail_call(&self, index: usize, fault: FakeFault) {
        self.state().faults.push((When::Number(index), fault));
    }

    /// Resolves when a [`FakeFault::Stall`] call has taken effect.
    pub async fn stalled(&self) {
        self.stall.notified().await;
    }

    /// A machine called `name` that is not any launch's: a namesake.
    pub fn add_foreign(&self, name: &str, generation: &str) {
        let mut state = self.state();
        let instance = format!("foreign:{}", state.next_instance);
        state.next_instance += 1;
        let labels = BTreeMap::from([(
            crate::provider::GENERATION.to_owned(),
            generation.to_owned(),
        )]);
        let vm = running(name, &instance, labels);
        state.vms.insert(name.to_owned(), vm);
    }

    /// The calls of `kind`, by what they named.
    #[must_use]
    pub fn calls_of(&self, kind: Call) -> Vec<String> {
        let state = self.state();
        state
            .calls
            .iter()
            .filter(|(call, _)| *call == kind)
            .map(|(_, what)| what.clone())
            .collect()
    }

    /// Log the call and take the fault scripted for it.
    fn enter(&self, call: Call, what: &str) -> Option<FakeFault> {
        let mut state = self.state();
        let number = state.calls.len();
        state.calls.push((call, what.to_owned()));
        let at = state.faults.iter().position(|(when, _)| match when {
            When::Kind(kind, times) => *kind == call && *times > 0,
            When::Number(n) => *n == number,
        })?;
        let (when, fault) = state.faults[at];
        match when {
            When::Kind(kind, times) if times > 1 => {
                state.faults[at] = (When::Kind(kind, times - 1), fault);
            }
            _ => {
                state.faults.remove(at);
            }
        }
        Some(fault)
    }

    /// Run `effect` unless the fault prevents it, then answer as the fault
    /// says.
    async fn act<T>(
        &self,
        call: Call,
        what: &str,
        effect: impl FnOnce(&mut State) -> T,
    ) -> Result<T, ProviderError> {
        let fault = self.enter(call, what);
        let error = |fault| Err(ProviderError::new(call.op(), fault));
        match fault {
            Some(FakeFault::Error(status)) => return error(Fault::Refused(status)),
            Some(FakeFault::Timeout) => return error(Fault::Timeout { seconds: 5 }),
            _ => {}
        }
        let value = effect(&mut self.state());
        match fault {
            Some(FakeFault::LostReply) => error(Fault::Unreachable),
            Some(FakeFault::Stall) => {
                self.stall.notify_one();
                std::future::pending().await
            }
            _ => Ok(value),
        }
    }

    fn vm_by_instance(&self, instance: &str) -> Option<Vm> {
        self.state()
            .vms
            .values()
            .find(|vm| vm.instance == instance)
            .cloned()
    }
}

fn running(name: &str, instance: &str, labels: BTreeMap<String, String>) -> Vm {
    Vm {
        name: name.to_owned(),
        instance: instance.to_owned(),
        labels,
        status: VmStatus::Running,
        domain: format!("{name}.boxd.sh"),
    }
}

fn set_status(state: &mut State, instance: &str, status: VmStatus) {
    for vm in state.vms.values_mut().filter(|vm| vm.instance == instance) {
        vm.status = status;
    }
}

/// One `get`: a new machine answers `Starting` for its scripted polls.
fn poll(state: &mut State, name: &str) -> Option<Vm> {
    let mut vm = state.vms.get(name)?.clone();
    if let Some(left) = state.polls_left.get_mut(name) {
        if *left > 0 && vm.status == VmStatus::Running {
            *left -= 1;
            vm.status = VmStatus::Starting;
            vm.domain = String::new();
        }
    }
    Some(vm)
}

#[async_trait]
impl Provider for FakeProvider {
    async fn get(&self, name: &str) -> Result<Option<Vm>, ProviderError> {
        self.act(Call::Get, name, |state| poll(state, name)).await
    }

    async fn snapshot_ready(&self, snapshot: &Snapshot) -> Result<bool, ProviderError> {
        self.act(Call::SnapshotReady, &snapshot.id, |state| {
            state.snapshot_ready
        })
        .await
    }

    async fn create(&self, spec: &VmSpec) -> Result<Vm, ProviderError> {
        self.act(Call::Create, &spec.name, |state| {
            let instance = format!("fake:{}", state.next_instance);
            state.next_instance += 1;
            let vm = running(&spec.name, &instance, spec.labels.clone());
            let polls = state.boot_polls;
            state.polls_left.insert(spec.name.clone(), polls);
            state.vms.insert(spec.name.clone(), vm.clone());
            vm
        })
        .await
    }

    async fn node_health(&self, instance: &str) -> Result<bool, ProviderError> {
        let vm = self.vm_by_instance(instance);
        let healthy = match &vm {
            Some(vm) => self.node.health(vm).await,
            None => false,
        };
        self.act(Call::Health, instance, |_| healthy).await
    }

    async fn start_node(&self, instance: &str, sha256: &str) -> Result<NodeStart, ProviderError> {
        let vm = self.vm_by_instance(instance);
        let prevented = fault_prevents(self.peek(Call::StartNode));
        let started = match (&vm, prevented) {
            (Some(vm), false) => Some(self.node.start(vm, sha256).await),
            _ => None,
        };
        self.act(Call::StartNode, instance, |_| started)
            .await?
            .ok_or(ProviderError::new(
                ProviderOp::Exec,
                Fault::Refused(ProviderStatus::NotFound),
            ))
    }

    fn plan_labels(&self, generation: &str, plan: &PlanAccess) -> Option<BTreeMap<String, String>> {
        let id = match plan.choice() {
            PlanChoice::Claude => "claude",
            PlanChoice::Chatgpt => "chatgpt",
        };
        Some(BTreeMap::from([
            ("aura.plan".to_owned(), id.to_owned()),
            (
                "aura.plan_binding".to_owned(),
                generation[..16.min(generation.len())].to_owned(),
            ),
        ]))
    }

    fn recovery_labels(&self, generation: &str, member: &str) -> BTreeMap<String, String> {
        let enrolled = self.state().recovery_member.as_deref() == Some(member);
        if !enrolled {
            return BTreeMap::new();
        }
        BTreeMap::from([(
            "aura.recovery".to_owned(),
            generation[..8.min(generation.len())].to_owned(),
        )])
    }

    async fn attach_plan(
        &self,
        instance: &str,
        generation: &str,
        plan: &PlanAccess,
    ) -> Result<serde_json::Value, ProviderError> {
        let name = format!("plan-{generation}-{:?}", plan.choice());
        self.act(Call::AttachPlan, instance, |state| {
            state.plan_secrets.insert(name.clone());
            serde_json::json!({"provider": format!("{:?}", plan.choice()).to_lowercase(), "env": name})
        })
        .await
    }

    async fn remove_plan(&self, generation: &str, plan: PlanChoice) -> Result<(), ProviderError> {
        let name = format!("plan-{generation}-{plan:?}");
        self.act(Call::RemovePlan, &name, |state| {
            state.plan_secrets.remove(&name);
        })
        .await
    }

    async fn claim(
        &self,
        instance: &str,
        claim: &NodeClaim,
    ) -> Result<Result<NodeAnswer, NoReceipt>, ProviderError> {
        let fault = self.peek(Call::Claim);
        let answer = match self.vm_by_instance(instance) {
            Some(vm) if !fault_prevents(fault) => self.node.claim(&vm, claim).await,
            _ => None,
        };
        let answer = answer.ok_or_else(|| self.node.no_receipt());
        self.act(Call::Claim, instance, |_| answer).await
    }

    async fn pin_port(&self, instance: &str) -> Result<(), ProviderError> {
        self.act(Call::PinPort, instance, |s| {
            s.pinned.insert(instance.to_owned());
        })
        .await
    }

    async fn disable_challenge(&self, instance: &str) -> Result<(), ProviderError> {
        self.act(Call::Challenge, instance, |s| {
            s.unchallenged.insert(instance.to_owned());
        })
        .await
    }

    async fn retain(&self, instance: &str) -> Result<(), ProviderError> {
        self.act(Call::Retain, instance, |s| {
            s.retained.insert(instance.to_owned());
        })
        .await
    }

    async fn enroll_recovery(&self, enrollment: &Enrollment) -> Result<(), ProviderError> {
        self.act(Call::Enroll, &enrollment.instance, |s| {
            s.enrolled.insert(enrollment.instance.clone());
        })
        .await
    }

    async fn hibernate(&self, instance: &str) -> Result<(), ProviderError> {
        self.act(Call::Hibernate, instance, |s| {
            set_status(s, instance, VmStatus::Stopped);
        })
        .await
    }

    async fn start(&self, instance: &str) -> Result<(), ProviderError> {
        self.act(Call::Start, instance, |s| {
            let polls = s.boot_polls;
            let name = s
                .vms
                .values()
                .find(|vm| vm.instance == instance)
                .map(|vm| vm.name.clone());
            if let Some(name) = name {
                s.polls_left.insert(name, polls);
            }
            set_status(s, instance, VmStatus::Running);
        })
        .await
    }

    async fn destroy(&self, instance: &str) -> Result<(), ProviderError> {
        self.act(Call::Destroy, instance, |s| {
            s.vms.retain(|_, vm| vm.instance != instance);
        })
        .await
    }
}

impl FakeProvider {
    /// The fault the next call of `call` will meet, without taking it.
    fn peek(&self, call: Call) -> Option<FakeFault> {
        let state = self.state();
        let number = state.calls.len();
        state
            .faults
            .iter()
            .find(|(when, _)| match when {
                When::Kind(kind, times) => *kind == call && *times > 0,
                When::Number(n) => *n == number,
            })
            .map(|(_, fault)| *fault)
    }
}

/// Whether the fault stops the call before it takes effect.
const fn fault_prevents(fault: Option<FakeFault>) -> bool {
    matches!(fault, Some(FakeFault::Error(_) | FakeFault::Timeout))
}
