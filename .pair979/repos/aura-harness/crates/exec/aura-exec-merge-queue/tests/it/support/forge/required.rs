//! The fake forge's required checks on the target: what a read of its
//! protection and rulesets answers, the gate each check read got, and
//! how each check ended on a commit of the target.

#![allow(clippy::unwrap_used)]

use aura_exec_merge_queue::forge::{CheckGate, ForgeError, RevisionChecks};
use std::collections::{BTreeSet, HashMap};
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
    /// How a check ended on a commit, by commit and check name; one not
    /// set has none so named
    on_commit: Mutex<HashMap<(String, String), Result<RevisionChecks, ForgeError>>>,
    /// Each commit and check name a `commit_check` asked about, in order
    pub commit_reads: Mutex<Vec<(String, String)>>,
}

impl Default for RequiredChecks {
    fn default() -> Self {
        Self {
            answer: Mutex::new(Ok(BTreeSet::from(["ci".to_string()]))),
            gates: Mutex::default(),
            reads: Mutex::default(),
            on_commit: Mutex::default(),
            commit_reads: Mutex::default(),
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

    /// From now on, check `name` on commit `sha` reads `answer`.
    pub fn ended(&self, sha: &str, name: &str, answer: Result<RevisionChecks, ForgeError>) {
        let key = (sha.to_string(), name.to_string());
        self.on_commit.lock().unwrap().insert(key, answer);
    }

    /// A read of check `name` on commit `sha`.
    pub fn on_commit(&self, sha: &str, name: &str) -> Result<RevisionChecks, ForgeError> {
        let key = (sha.to_string(), name.to_string());
        self.commit_reads.lock().unwrap().push(key.clone());
        let answers = self.on_commit.lock().unwrap();
        answers
            .get(&key)
            .cloned()
            .unwrap_or(Ok(RevisionChecks::Empty))
    }
}
