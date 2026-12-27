//! Which tools a coordinator's turns offer, and that no other turn
//! offers the queue and channel views.

use super::super::*;
use crate::event_loop::subagents::tests::fixture;

#[test]
fn coordinator_turns_only_assign_and_check_in() {
    let fixture = fixture("unused");
    let workspace = lock(&fixture.hub.registry).data_dir().to_path_buf();
    let (_, tools) = fixture.hub.turn(Some(COORDINATOR_DEFINITION), &workspace);
    let mut names: Vec<&str> = tools.iter().map(|t| t.name.as_str()).collect();
    names.sort_unstable();
    assert_eq!(
        names,
        [
            "assign",
            "channel_tasks",
            "checkpoint_now",
            "cloud_replace",
            "cloud_status",
            "edit_memory",
            "forget",
            "get_agent_state",
            "list_agents",
            "list_models",
            "local_git",
            "manage_members",
            "member_log",
            "queue_cancel",
            "queue_hold",
            "queue_lease",
            "queue_prioritize",
            "queue_release_lease",
            "queue_requeue",
            "queue_resume",
            "queue_runner",
            "queue_status",
            "queue_unpark",
            "recall",
            "recover_work",
            "refresh_sign_in",
            "remember",
            "select_model",
            "send_to_agent",
            "todo_write",
            "unsaved_work"
        ],
        "and its memories, which every agent keeps"
    );
}

#[test]
fn only_coordinator_turns_offer_the_queue_and_channel_views() {
    let fixture = fixture("unused");
    let workspace = lock(&fixture.hub.registry).data_dir().to_path_buf();
    for definition in [None, Some("rust-engineer")] {
        let (_, tools) = fixture.hub.turn(definition, &workspace);
        assert!(
            !tools.iter().any(|t| t.name.starts_with("queue_")
                || t.name.starts_with("cloud_")
                || t.name.starts_with("member")
                || t.name == "manage_members"
                || t.name == "refresh_sign_in"
                || t.name == "channel_tasks"),
            "{definition:?}"
        );
    }
}
