//! What a channel with leads tells its coordinator, its leads and their
//! members, and the tools a lead gets.

use super::super::*;
use super::support::{add_member, new_channel};
use crate::agent_definitions::{LEAD_DEFINITION, LEAD_TOOLS};
use crate::event_loop::subagents::task_tool_definition;
use crate::event_loop::subagents::tests::{fixture, Fixture};

fn code_of(fixture: &Fixture, agent: AgentId) -> String {
    lock(&fixture.hub.registry)
        .find(agent)
        .and_then(|a| a.code.clone())
        .unwrap()
}

#[tokio::test]
async fn the_coordinator_follows_a_lead_by_one_line_and_the_lead_its_own_members() {
    let fixture = fixture("unused");
    let channel = create_channel(&fixture.hub, new_channel("site"))
        .await
        .unwrap();
    let root = channel.coordinator;
    let lead = add_member(&fixture, root, LEAD_DEFINITION);
    let docs = add_member(&fixture, root, "engineer");
    let users = add_member(&fixture, lead, "rust-engineer");
    let index = add_member(&fixture, lead, "tests");
    lock(&fixture.hub.cloud_turns).insert(users);
    let [lead_code, docs_code, users_code, index_code] =
        [lead, docs, users, index].map(|agent| code_of(&fixture, agent));

    let now = members_now(&fixture.hub, root).unwrap();
    assert!(
        now.contains(&format!(
            "- {lead_code} (lead): free, leads 2 member(s), 1 working\n"
        )),
        "{now}"
    );
    assert!(now.contains(&format!("- {docs_code}: free\n")), "{now}");
    assert!(
        !now.contains(&users_code),
        "the lead's members are its to follow: {now}"
    );

    let led = members_now(&fixture.hub, lead).unwrap();
    assert_eq!(
        led,
        format!("<members_now>\n- {users_code}: working\n- {index_code}: free\n</members_now>")
    );

    let block = channel_prompt(&fixture.hub, root).unwrap();
    assert!(
        block.contains(&format!("- {lead_code} lead #1 (lead)\n")),
        "{block}"
    );
    assert!(!block.contains(&users_code), "{block}");
    assert!(block.contains("to a new `lead`"), "{block}");
}

#[tokio::test]
async fn a_lead_and_its_members_are_told_who_they_answer_to() {
    let fixture = fixture("unused");
    let channel = create_channel(&fixture.hub, new_channel("site"))
        .await
        .unwrap();
    let root = channel.coordinator;
    let lead = add_member(&fixture, root, LEAD_DEFINITION);
    let docs = add_member(&fixture, root, "engineer");
    let users = add_member(&fixture, lead, "rust-engineer");
    let index = add_member(&fixture, lead, "tests");
    let [root_code, lead_code, docs_code, index_code] =
        [root, lead, docs, index].map(|agent| code_of(&fixture, agent));

    let block = channel_prompt(&fixture.hub, lead).unwrap();
    assert!(
        block.contains(&format!(
            "a lead in the channel #site: Website relaunch. {root_code} gave"
        )),
        "{block}"
    );
    for rule in [
        "What you write goes to your boss",
        "send your boss one short report with `send_to_agent`",
        "Hand out every piece of work with `assign`",
    ] {
        assert!(block.contains(rule), "{rule}: {block}");
    }

    let block = channel_prompt(&fixture.hub, users).unwrap();
    assert!(
        block.contains(&format!("which {lead_code} coordinates")),
        "{block}"
    );
    assert!(
        block.contains(&format!("Other members: {index_code}")),
        "{block}"
    );
    assert!(
        !block.contains(&docs_code),
        "another team's member: {block}"
    );
}

#[test]
fn a_lead_gets_the_lead_tools_and_is_never_a_subagent() {
    let fixture = fixture("unused");
    let workspace = lock(&fixture.hub.registry).data_dir().to_path_buf();
    let (_, tools) = fixture.hub.turn(Some(LEAD_DEFINITION), &workspace);
    let names: Vec<&str> = tools.iter().map(|tool| tool.name.as_str()).collect();
    assert!(names.contains(&"assign"), "{names:?}");
    assert!(names.contains(&"queue_status"), "{names:?}");
    assert!(
        LEAD_TOOLS.iter().all(|tool| names.contains(tool)),
        "{names:?}"
    );
    assert!(!names.contains(&"queue_cancel"), "{names:?}");
    assert!(!names.contains(&"run_command"), "{names:?}");
    assert!(!names.contains(&"read_file"));
    assert!(!names.contains(&"search_code"));
    assert!(!names.contains(&"queue_runner"), "{names:?}");
    assert!(!names.contains(&"local_git"), "{names:?}");

    let definitions = lock(&fixture.hub.definitions);
    let task = task_tool_definition(&definitions).unwrap();
    let names = task.input_schema["properties"]["subagent_type"]["enum"]
        .as_array()
        .unwrap();
    assert!(
        names.iter().all(|name| name != LEAD_DEFINITION),
        "{names:?}"
    );
}
