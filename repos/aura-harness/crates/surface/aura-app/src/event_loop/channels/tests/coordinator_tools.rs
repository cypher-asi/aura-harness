//! Which tools a coordinator's turns offer, and that no other turn
//! offers the queue and channel views.

use super::super::*;
use crate::event_loop::subagents::tests::fixture;

#[test]
fn coordinator_turns_offer_only_focused_reads_and_coordination() {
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
            "read_file",
            "recall",
            "recover_work",
            "refresh_sign_in",
            "remember",
            "search_code",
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

#[tokio::test]
async fn cloud_coordinator_can_look_up_answers_but_not_change_or_run_code() {
    let fixture = fixture("unused");
    let channel = create_channel(&fixture.hub, super::support::new_channel("site"))
        .await
        .unwrap();
    let ask = fixture.hub.cloud_turn(channel.coordinator);
    let prompt = ask.system_prompt.unwrap();
    for rule in [
        "Answer questions and follow-ups directly",
        "don't create todos",
        "Delegate deep analysis",
        "`plan_only`",
        "to start a new cloud member",
    ] {
        assert!(prompt.contains(rule), "{rule}: {prompt}");
    }
    assert!(!prompt.contains("you can't read, run or edit code"));
    for allowed in ["read_file", "search_code", "assign", "send_to_agent"] {
        assert!(
            !ask.tools_off.iter().any(|name| name == allowed),
            "{allowed}"
        );
    }
    for denied in [
        "write_file",
        "edit_file",
        "delete_file",
        "run_command",
        "task",
    ] {
        assert!(
            ask.tools_off.iter().any(|name| name == denied),
            "{denied}: {:?}",
            ask.tools_off
        );
    }
}
