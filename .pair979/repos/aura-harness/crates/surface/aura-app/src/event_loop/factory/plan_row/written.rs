//! The `create_plan` calls of a cloud member's turn, followed as they
//! stream, so the plan row tracks a plan the moment it is written.
//!
//! A member often writes its plan and goes straight on building it in the
//! same turn: no planning turn ends, so the hub's copy of the plan is not
//! started from the turn's end (`hooks::start_progress`). Without this
//! its row would read the machine's plan file, which nothing updates, and
//! stay at 0/N however far the member got, or follow the plan of its last
//! task. A call that succeeded while the member is in the flow makes the
//! plan it wrote the one its row tracks ([`PlanProgress::start`]).
//!
//! [`PlanProgress::start`]: super::PlanProgress::start

use super::super::turn::plan_of_call;
use aura_core_types::AgentId;
use aura_exec_tools::plan_tools::{plan_path_from_output, PlanFile, CREATE_PLAN_TOOL_NAME};
use std::collections::HashMap;
use std::sync::{Mutex, MutexGuard, PoisonError};

/// The `create_plan` calls under way of each member, by call id, with
/// their input so far.
#[derive(Debug, Default)]
pub(crate) struct PlanCalls {
    calls: Mutex<HashMap<AgentId, HashMap<String, String>>>,
}

impl PlanCalls {
    fn calls(&self) -> MutexGuard<'_, HashMap<AgentId, HashMap<String, String>>> {
        self.calls.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// `agent` started call `id` of tool `name`: followed when it writes
    /// a plan.
    pub(crate) fn started(&self, agent: AgentId, id: &str, name: &str) {
        if name == CREATE_PLAN_TOOL_NAME {
            let mut calls = self.calls();
            calls
                .entry(agent)
                .or_default()
                .insert(id.to_string(), String::new());
        }
    }

    /// `agent`'s call `id` has `input` so far.
    pub(crate) fn input(&self, agent: AgentId, id: &str, input: &str) {
        let mut calls = self.calls();
        let call = calls.get_mut(&agent).and_then(|calls| calls.get_mut(id));
        if let Some(latest) = call {
            input.clone_into(latest);
        }
    }

    /// `agent`'s call `id` ended with `result`, `ok` or failed: the path
    /// and the plan it wrote, when it was a `create_plan` call that saved
    /// one and its input can be read.
    pub(crate) fn ended(
        &self,
        agent: AgentId,
        id: &str,
        (result, ok): (&str, bool),
    ) -> Option<(String, PlanFile)> {
        let input = {
            let mut calls = self.calls();
            let member = calls.get_mut(&agent)?;
            let input = member.remove(id);
            if member.is_empty() {
                calls.remove(&agent);
            }
            input?
        };
        if !ok {
            return None;
        }
        let path = plan_path_from_output(result)?.to_string();
        let input = serde_json::from_str(&input).ok()?;
        Some((path, plan_of_call(&input)?))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const INPUT: &str = r#"{"name":"Bench","overview":"o","plan":"body",
        "todos":[{"id":"a","content":"Step a"},{"id":"b","content":"Step b"}]}"#;
    const SAVED: &str = "Plan saved: .aura/plans/bench_1.plan.md\nCreated plan";

    #[test]
    fn a_saved_create_plan_call_gives_its_path_and_plan() {
        let calls = PlanCalls::default();
        let agent = AgentId::generate();
        calls.started(agent, "c1", CREATE_PLAN_TOOL_NAME);
        calls.input(agent, "c1", r#"{"name":"Be"#);
        calls.input(agent, "c1", INPUT);
        let (path, plan) = calls.ended(agent, "c1", (SAVED, true)).expect("a plan");
        assert_eq!(path, ".aura/plans/bench_1.plan.md");
        assert_eq!(plan.meta.name, "Bench");
        assert_eq!(plan.progress(), (0, 2));
        assert!(calls.ended(agent, "c1", (SAVED, true)).is_none(), "once");
    }

    #[test]
    fn other_tools_and_failed_calls_give_nothing() {
        let calls = PlanCalls::default();
        let agent = AgentId::generate();
        calls.started(agent, "r1", "read_file");
        calls.input(agent, "r1", INPUT);
        assert!(calls.ended(agent, "r1", (SAVED, true)).is_none());
        calls.started(agent, "c1", CREATE_PLAN_TOOL_NAME);
        calls.input(agent, "c1", INPUT);
        assert!(calls.ended(agent, "c1", ("denied", false)).is_none());
        assert!(calls.calls().is_empty(), "nothing left behind");
    }
}
