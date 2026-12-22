//! What answers in place of the node on a fake machine. The default,
//! [`ScriptedNode`], answers like aura-node's `CloudNode::apply_claim`
//! (claiming twice with the same values is harmless). aura-app's tests plug
//! in the real in-process node instead.

use crate::provider::{NoReceipt, NodeAnswer, NodeClaim, NodeStart, Vm};
use crate::wire::MaskedTail;
use async_trait::async_trait;
use std::collections::BTreeSet;
use std::sync::{Arc, Mutex, MutexGuard};

/// The node on a fake machine.
#[async_trait]
pub trait NodeHandler: Send + Sync {
    async fn health(&self, vm: &Vm) -> bool;
    async fn start(&self, vm: &Vm, sha256: &str) -> NodeStart;
    async fn claim(&self, vm: &Vm, claim: &NodeClaim) -> Option<NodeAnswer>;
    /// Why a claim that answered `None` brought no receipt.
    fn no_receipt(&self) -> NoReceipt {
        NoReceipt::Undecodable
    }
}

/// A node whose answers a test sets.
#[derive(Clone)]
pub struct ScriptedNode(Arc<Mutex<Script>>);

/// The scripted node's behavior and what it saw.
#[derive(Debug, Clone)]
pub struct Script {
    /// The build its claim answers with.
    pub build: String,
    /// Instances whose node is up.
    pub running: BTreeSet<String>,
    /// The start script's exit code.
    pub start_exit: i32,
    /// Whether the binary differs from the pinned release.
    pub release_mismatch: bool,
    /// The node log the start reports.
    pub log: String,
    /// Replaces the claim answer when set; `Some(None)` is no receipt.
    pub answer: Option<Option<NodeAnswer>>,
    /// Why a claim without an answer has none.
    pub no_receipt: NoReceipt,
    /// Every claim's node id and token hash, in order.
    pub claims: Vec<(String, String)>,
    /// Number of plan templates submitted with each claim.
    pub claim_plan_counts: Vec<usize>,
}

impl ScriptedNode {
    /// A node of `build` that starts and claims cleanly.
    #[must_use]
    pub fn new(build: &str) -> Self {
        Self(Arc::new(Mutex::new(Script {
            build: build.to_owned(),
            running: BTreeSet::new(),
            start_exit: 0,
            release_mismatch: false,
            log: "aura-node listening on 0.0.0.0:8080\n".into(),
            answer: None,
            no_receipt: NoReceipt::Undecodable,
            claims: Vec::new(),
            claim_plan_counts: Vec::new(),
        })))
    }

    /// The script, to read or change.
    pub fn script(&self) -> MutexGuard<'_, Script> {
        self.0
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }
}

#[async_trait]
impl NodeHandler for ScriptedNode {
    async fn health(&self, vm: &Vm) -> bool {
        self.script().running.contains(&vm.instance)
    }

    async fn start(&self, vm: &Vm, _sha256: &str) -> NodeStart {
        let mut script = self.script();
        let ok = script.start_exit == 0 && !script.release_mismatch;
        if ok {
            script.running.insert(vm.instance.clone());
        }
        NodeStart {
            exit_code: Some(if script.release_mismatch {
                1
            } else {
                script.start_exit
            }),
            release_mismatch: script.release_mismatch,
            log: MaskedTail::from_output(&script.log),
        }
    }

    async fn claim(&self, vm: &Vm, claim: &NodeClaim) -> Option<NodeAnswer> {
        let mut script = self.script();
        if !script.running.contains(&vm.instance) {
            return None;
        }
        script
            .claims
            .push((claim.node_id.clone(), claim.node_token.hash().to_hex()));
        script.claim_plan_counts.push(claim.plans.len());
        if let Some(answer) = &script.answer {
            return answer.clone();
        }
        Some(NodeAnswer {
            node_id: claim.node_id.clone(),
            build: script.build.clone(),
            port: 8080,
            protocol: 2,
            sealed: 0,
            tools: vec!["git_ship".into(), "git_push".into()],
            features: vec!["turn_input".into()],
        })
    }

    fn no_receipt(&self) -> NoReceipt {
        self.script().no_receipt
    }
}
