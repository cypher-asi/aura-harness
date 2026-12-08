//! The fake forge's required checks on the target: what a read of its
//! protection and rulesets answers, and the gate each check read got.

#![allow(clippy::unwrap_used)]

use aura_exec_merge_queue::forge::{CheckGate, ForgeError};
use std::collections::BTreeSet;
use std::sync::Mutex;

/// What `required_checks` answers. A fake check read returns its scripted
/// snapshot whatever the gate (it has no per-check names), so the default
/// requires one check: the land step then waits on the script.
pub struct RequiredChecks {
    answer: Mutex<Result<BTreeSet<String>, ForgeError>>,
    /// The gate of each check read, in order
    pub gates: Mutex<Vec<CheckGate>>,
    /// How many times the queue read them
    pub reads: Mutex<usize>,
}

impl Default for RequiredChecks {
    fn default() -> Self {
        Self {
            answer: Mutex::new(Ok(BTreeSet::from(["ci".to_string()]))),
            gates: Mutex::default(),
            reads: Mutex::default(),
        }
    }
}

impl RequiredChecks {
    /// From now on, reads answer `answer`.
    pub fn answer(&self, answer: Result<&[&str], ForgeError>) {
        let names = answer.map(|names| names.iter().map(ToString::to_string).collect());
        *self.answer.lock().unwrap() = names;
    }

    /// A read of them.
    pub fn read(&self) -> Result<BTreeSet<String>, ForgeError> {
        *self.reads.lock().unwrap() += 1;
        self.answer.lock().unwrap().clone()
    }

    /// A check read under `gate`.
    pub fn saw(&self, gate: &CheckGate) {
        self.gates.lock().unwrap().push(gate.clone());
    }
}
