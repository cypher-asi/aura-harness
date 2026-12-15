use super::{context_window_for_model, NODE_TOOL_RUN};

#[test]
fn context_window_reexport_resolves_via_engine() {
    // The engine owns the comprehensive table tests; this one
    // smoke test confirms the local re-export still resolves so
    // a future refactor that drops the `pub(crate) use` line
    // breaks loudly here.
    assert_eq!(context_window_for_model("claude-opus-4-7"), 1_000_000);
    assert_eq!(context_window_for_model("unknown-model-xyz"), 200_000);
}

#[test]
fn a_ship_ends_before_the_nodes_tool_call_is_dropped() {
    let margin = std::time::Duration::from_secs(30);
    assert!(aura_exec_tools::git_tool::SHIP_BUDGET + margin <= NODE_TOOL_RUN);
}

#[test]
fn unlimited_max_turns_lifts_every_step_limit() {
    let directory = tempfile::tempdir().unwrap();
    let mut session = crate::gateway::session::Session::new(directory.path().to_path_buf());
    let capped = session.agent_loop_config();
    assert_eq!(capped.max_iterations, aura_core_types::MAX_TURNS as usize);
    assert_eq!(capped.max_turns_per_task, aura_core_types::MAX_TURNS);
    assert_eq!(capped.max_iterations_per_task, aura_core_types::MAX_TURNS);

    session.max_turns = u32::MAX;
    let unlimited = session.agent_loop_config();
    assert_eq!(unlimited.max_iterations, usize::MAX);
    assert_eq!(unlimited.max_turns_per_task, u32::MAX);
    assert_eq!(unlimited.max_iterations_per_task, u32::MAX);
}

#[test]
fn a_sessions_tool_calls_get_the_nodes_limit() {
    let directory = tempfile::tempdir().unwrap();
    let session = crate::gateway::session::Session::new(directory.path().to_path_buf());
    assert_eq!(session.agent_loop_config().per_tool_timeout, NODE_TOOL_RUN);
}
