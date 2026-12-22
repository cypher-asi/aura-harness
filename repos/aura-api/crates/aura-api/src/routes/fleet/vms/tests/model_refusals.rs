//! The error contract of a model request: every way it can be refused
//! says who stopped it and what happened, in words of its own.
//!
//! One shared sentence for seventeen causes is what made a node too old
//! for the update read as a plan that could not be verified. The table is
//! read from the source, so a new operation without its own message
//! fails here.

use super::explain::{explain, Refused};
use aura_launch::wire::{Code, Next, Party, Phase};
use std::collections::BTreeSet;

const VM: &str = "aura-vm-0123456789abcdef0123456789abcdef";

/// Every `operation = Some("…")` the model action sets, from its source.
fn operations() -> BTreeSet<&'static str> {
    let sources = [
        include_str!("../model.rs"),
        include_str!("../model/selection.rs"),
    ];
    let found: BTreeSet<_> = sources
        .iter()
        .flat_map(|source| source.split("operation = Some(\"").skip(1))
        .filter_map(|rest| rest.split('"').next())
        .collect();
    assert!(found.len() >= 17, "the source scan found only {found:?}");
    found
}

fn refused(stage: &'static str, operation: Option<&'static str>, exit_code: Option<i32>) -> String {
    let failure = explain(Refused {
        stage,
        operation,
        exit_code,
        cleanup: "none",
        vm: Some(VM),
    })
    .unwrap_or_else(|| panic!("{stage} {operation:?} has no explanation"));
    let label = format!("{stage} {operation:?}");
    assert_eq!(
        (failure.phase, &failure.code),
        (Phase::FirstTurn, &Code::ModelAccess),
        "{label}"
    );
    assert!(Party::NAMED.contains(&failure.party()), "{label}");
    assert_ne!(failure.next, Next::Unknown, "{label}");
    assert!(
        failure.message.contains(VM) || failure.party() != Party::Node,
        "{label}"
    );
    // boxd is named only when boxd is who stopped it.
    assert_eq!(
        failure.message.contains("boxd"),
        failure.party() == Party::Boxd,
        "{label}: {}",
        failure.message
    );
    let shown = failure.to_string();
    let place = failure.party().place().unwrap();
    assert!(
        shown.starts_with(&format!("Cloud model selection failed {place}: ")),
        "{shown}"
    );
    failure.message
}

#[test]
fn every_model_operation_is_refused_in_its_own_words() {
    let unnamed = refused("model_plan", None, None);
    let mut said = BTreeSet::from([unnamed]);
    for operation in operations() {
        let message = refused("model_plan", Some(operation), None);
        assert!(
            said.insert(message.clone()),
            "{operation} shares its message: {message}"
        );
    }
    for stage in ["model_access", "model_readiness", "model_node"] {
        assert!(said.insert(refused(stage, None, None)), "{stage}");
    }
    // The Gateway stage and the Gateway operation are one failure.
    assert!(said.contains(&refused("model_gateway", None, None)));
}

#[test]
fn a_command_that_ran_and_failed_is_the_nodes_refusal_with_its_status() {
    let table = [
        ("node_probe", None, "boxd could not run a command"),
        ("node_probe", Some(127), "exited with status 127"),
        ("node_exit", Some(2), "exited with status 2"),
    ];
    for (operation, exit_code, said) in table {
        let message = refused("model_plan", Some(operation), exit_code);
        assert!(message.contains(said), "{message}");
    }
}

#[test]
fn an_old_node_is_the_nodes_refusal_and_says_the_machine_needs_replacing() {
    let failure = explain(Refused {
        stage: "model_node",
        operation: Some("node_probe"),
        exit_code: None,
        cleanup: "none",
        vm: Some(VM),
    })
    .unwrap();
    assert_eq!(failure.party(), Party::Node);
    assert_eq!(failure.next, Next::None, "no retry gets past an old build");
    assert_eq!(
        failure.to_string(),
        format!(
            "Cloud model selection failed on the node: The node on VM `{VM}` is a build from \
             before model selection: its `aura node claim` has no `--model-only`. Nothing \
             changed on the VM. This machine needs replacing: start this member on a new VM."
        )
    );
}
