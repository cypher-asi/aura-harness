//! Creating channels, their coordinators and what coordinators may do.

use super::super::*;
use super::support::{add_member, agent_count, new_channel, spawn_under, store};
use crate::event_loop::subagents::tests::{fixture, Fixture};
use crate::event_loop::subagents::{assign_tool_definition, task_tool_definition};

#[tokio::test]
async fn create_channel_writes_the_channel_and_its_coordinator_together() {
    let fixture = fixture("unused");
    let channel = create_channel(&fixture.hub, new_channel("  site  "))
        .await
        .unwrap();
    assert_eq!(channel.slug, "site");

    let store = store(&fixture);
    assert_eq!(store.get(&channel.id).unwrap().as_ref(), Some(&channel));
    assert_eq!(store.by_slug("site").unwrap().as_ref(), Some(&channel));

    let registry = lock(&fixture.hub.registry);
    let coordinator = registry.find(channel.coordinator).unwrap().clone();
    let folder = registry.data_dir().join("channels").join("site");
    assert_eq!(
        coordinator.definition.as_deref(),
        Some(COORDINATOR_DEFINITION)
    );
    assert_eq!(coordinator.name, "coordinator");
    assert!(coordinator.code.is_some());
    assert!(coordinator.project_id.is_some());
    assert_eq!(coordinator.folder.as_deref(), Some(folder.as_path()));
    assert!(folder.is_dir());

    let members = store.members(&channel.id).unwrap();
    assert_eq!(members.len(), 1);
    assert_eq!(members[0].agent_id, channel.coordinator);
    assert_eq!(members[0].role, MemberRole::Coordinator);

    let rows = registry.store().load().unwrap().agents;
    let row = rows
        .iter()
        .find(|row| row.agent_id == channel.coordinator)
        .unwrap();
    assert_eq!(row.code, coordinator.code);
}

#[tokio::test]
async fn invalid_and_taken_slugs_are_rejected_without_registering_anyone() {
    let fixture = fixture("unused");
    create_channel(&fixture.hub, new_channel("site"))
        .await
        .unwrap();
    let before = agent_count(&fixture);

    for slug in ["", "Not Valid", "under_score", &"a".repeat(41)] {
        let error = create_channel(&fixture.hub, new_channel(slug))
            .await
            .unwrap_err();
        assert!(
            format!("{error:#}").contains("invalid channel name"),
            "{slug}: {error:#}"
        );
    }
    let error = create_channel(&fixture.hub, new_channel("site"))
        .await
        .unwrap_err();
    assert!(
        format!("{error:#}").contains("is another channel's slug"),
        "{error:#}"
    );

    assert_eq!(agent_count(&fixture), before);
    assert_eq!(store(&fixture).list().unwrap().len(), 1);
}

/// The code of `agent`.
fn code_of(fixture: &Fixture, agent: AgentId) -> String {
    lock(&fixture.hub.registry)
        .find(agent)
        .and_then(|a| a.code.clone())
        .unwrap()
}

#[tokio::test]
async fn channel_prompt_gives_the_coordinator_the_channel_and_how_it_works() {
    let fixture = fixture("unused");
    let channel = create_channel(&fixture.hub, new_channel("site"))
        .await
        .unwrap();
    let code = code_of(&fixture, channel.coordinator);
    let member = add_member(&fixture, channel.coordinator, "reviewer");

    let prompt = channel_prompt(&fixture.hub, channel.coordinator).unwrap();
    assert!(prompt.starts_with("<channel>\nYou coordinate the channel #site: Website relaunch\n"));
    assert!(prompt.contains("Ship the new marketing site."), "{prompt}");
    assert!(
        prompt.contains(&format!("- {code} coordinator (you)\n")),
        "{prompt}"
    );
    assert!(
        prompt.contains(&format!("- {} reviewer", code_of(&fixture, member))),
        "{prompt}"
    );
    assert!(prompt.contains("in <members_now>"), "{prompt}");
    for rule in [
        "You don't do the work",
        "with `assign`",
        "never how to do it",
        "subagents included, is its own call",
        "with a blank line between them",
        "You decide.",
        "Never wait for an approval, a pick or a go-ahead.",
        "starts with `/plan` asks for a plan the user reviews",
        "only the user starts its build",
        "Run independent work side by side",
        "Set `after` on a todo",
        "Set that todo's `needs_user`",
        "keep every other todo moving",
        "Lead with the result or the choice you made.",
    ] {
        assert!(prompt.contains(rule), "{rule}: {prompt}");
    }
    assert_verification_rules(&prompt);
    let nobody = format!("marks \"{}\"", super::super::open_todos::NOBODY_ON_IT);
    assert!(prompt.contains(&nobody), "{nobody}: {prompt}");
    assert!(prompt.ends_with("</channel>"));

    let outsider = lock(&fixture.hub.registry).active().agent_id();
    assert_eq!(channel_prompt(&fixture.hub, outsider), None);
    assert_eq!(members_now(&fixture.hub, outsider), None);
    assert_eq!(
        members_now(&fixture.hub, member),
        None,
        "only the coordinator hears what members are doing"
    );
}

#[tokio::test]
async fn the_coordinator_block_stays_the_same_while_members_come_and_go_from_work() {
    let mut fixture = fixture("Looks good.");
    let channel = create_channel(&fixture.hub, new_channel("site"))
        .await
        .unwrap();
    let lead = channel.coordinator;
    assert_eq!(members_now(&fixture.hub, lead), None, "no members yet");
    let member = add_member(&fixture, lead, "reviewer");
    let code = code_of(&fixture, member);
    let block = channel_prompt(&fixture.hub, lead).unwrap();
    assert_eq!(
        members_now(&fixture.hub, lead).unwrap(),
        format!("<members_now>\n- {code}: free\n</members_now>")
    );

    lock(&fixture.hub.registry)
        .set_title(member, "Review the footer")
        .unwrap();
    lock(&fixture.hub.cloud_turns).insert(member);
    spawn_under(&mut fixture, member).await;
    fixture.hub.standing.set_queued(member, 2);

    assert_eq!(
        channel_prompt(&fixture.hub, lead).unwrap(),
        block,
        "the system prompt's block is byte for byte the same, so its cache holds"
    );
    assert_eq!(
        members_now(&fixture.hub, lead).unwrap(),
        format!(
            "<members_now>\n- {code}: working on \"Review the footer\", 2 queued, 1 subagent(s)\n</members_now>"
        )
    );
    fixture.hub.standing.set_queued(member, 0);
    lock(&fixture.hub.cloud_turns).remove(&member);
    assert!(members_now(&fixture.hub, lead)
        .unwrap()
        .contains(&format!("- {code}: free, last on \"Review the footer\"")));
}

#[tokio::test]
async fn channel_prompt_tells_a_member_how_members_work_together() {
    let mut fixture = fixture("Looks good.");
    let channel = create_channel(&fixture.hub, new_channel("site"))
        .await
        .unwrap();
    let lead = code_of(&fixture, channel.coordinator);
    let member = add_member(&fixture, channel.coordinator, "reviewer");
    let other = add_member(&fixture, channel.coordinator, "tests");
    let subagent = spawn_under(&mut fixture, member).await;

    let prompt = channel_prompt(&fixture.hub, member).unwrap();
    assert!(
        prompt.starts_with(&format!(
            "<channel>\nYou are {} reviewer #",
            code_of(&fixture, member)
        )),
        "{prompt}"
    );
    assert!(
        prompt.contains(&format!(
            "a member of the channel #site: Website relaunch, which {lead} coordinates."
        )),
        "{prompt}"
    );
    assert!(
        prompt.contains(&format!(
            "Other members: {} tests",
            code_of(&fixture, other)
        )),
        "{prompt}"
    );
    assert!(prompt.contains("whether to hand parts of it to subagents with `task`"));
    assert!(
        prompt.contains("each `task` with its `todo_id` and `paths`, so they run side by side"),
        "{prompt}"
    );
    assert!(prompt.contains("with `send_to_agent`, by code, only what it alone knows"));
    assert!(
        prompt.contains("Never stop or hand work back because context, tokens or budget seem low."),
        "{prompt}"
    );
    assert!(prompt.contains(&format!("or ask {lead} to assign it.")));
    assert!(prompt.contains(&format!("Keep {lead} to results, blockers and decisions.")));
    assert_eq!(
        channel_prompt(&fixture.hub, subagent),
        None,
        "a subagent hears from the agent that spawned it"
    );
}

#[test]
fn the_coordinator_is_listed_but_never_spawned_or_assigned() {
    let fixture = fixture("unused");
    let definitions = lock(&fixture.hub.definitions);
    assert!(definitions.get(COORDINATOR_DEFINITION).is_some());
    let task = task_tool_definition(&definitions).unwrap();
    let assign = assign_tool_definition(&definitions).unwrap();
    for names in [
        &task.input_schema["properties"]["subagent_type"]["enum"],
        &assign.input_schema["properties"]["agent"]["enum"],
    ] {
        let names = names.as_array().unwrap();
        assert!(names.iter().any(|name| name == "reviewer"), "{names:?}");
        assert!(
            names.iter().all(|name| name != COORDINATOR_DEFINITION),
            "{names:?}"
        );
    }
    drop(definitions);
    assert!(
        fixture
            .hub
            .definition_summaries()
            .iter()
            .any(|summary| summary.name == COORDINATOR_DEFINITION),
        "the AGENTS tab shows the coordinator, to edit it"
    );
}

#[test]
fn the_coordinator_can_assign_each_3d_specialist_and_knows_what_each_is_for() {
    let fixture = fixture("unused");
    let definitions = lock(&fixture.hub.definitions);
    let assign = assign_tool_definition(&definitions).unwrap();
    let names = assign.input_schema["properties"]["agent"]["enum"]
        .as_array()
        .unwrap()
        .clone();
    let catalog = assign.description.clone();
    drop(definitions);
    for name in ["3d-artist", "tech-artist", "rigger", "unreal-dev", "render"] {
        assert!(names.iter().any(|n| n == name), "{name} in {names:?}");
        assert!(catalog.contains(name), "{name} described in:\n{catalog}");
    }
    assert!(super::super::prompt::COORDINATOR_RULES.contains("3D work goes to the 3D specialists"));
}

#[test]
fn assign_schema_requires_only_the_brief_and_accepts_null_options() {
    use serde_json::json;

    let fixture = fixture("unused");
    let assign = assign_tool_definition(&lock(&fixture.hub.definitions)).unwrap();
    let schema = &assign.input_schema;
    assert_eq!(schema["required"], json!(["subject", "prompt"]));
    let properties = &schema["properties"];
    for key in ["subject", "prompt"] {
        assert_eq!(properties[key]["type"], "string", "{key}");
    }
    for (key, kind) in [
        ("to", "string"),
        ("agent", "string"),
        ("todo_id", "string"),
        ("placement", "string"),
        ("delivery", "string"),
        ("attachments", "array"),
        ("fresh", "boolean"),
        ("withdraw", "boolean"),
        ("plan_only", "boolean"),
    ] {
        assert_eq!(properties[key]["type"], json!([kind, "null"]), "{key}");
    }
    assert_eq!(properties["attachments"]["items"]["type"], "string");
    let agents = properties["agent"]["enum"].as_array().unwrap();
    assert!(agents.contains(&json!(null)));
}

#[test]
fn the_coordinator_is_told_how_to_reach_a_busy_member() {
    let fixture = fixture("unused");
    let assign = assign_tool_definition(&lock(&fixture.hub.definitions)).unwrap();
    let delivery = &assign.input_schema["properties"]["delivery"];
    assert_eq!(
        delivery["enum"],
        serde_json::json!(["inject", "interrupt", "queue", null])
    );
    let rules = super::super::prompt::COORDINATOR_RULES;
    for word in ["`inject`", "`interrupt`", "`queue`"] {
        assert!(assign.description.contains(word), "{word}");
        assert!(rules.contains(word), "{word}");
    }
}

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

#[test]
fn coordinator_turns_are_not_sent_back_to_their_todos() {
    let fixture = fixture("unused");
    let workspace = lock(&fixture.hub.registry).data_dir().to_path_buf();
    let (coordinator, _) = fixture.hub.turn(Some(COORDINATOR_DEFINITION), &workspace);
    let (own, _) = fixture.hub.turn(None, &workspace);
    assert!(
        !coordinator.continue_open_todos,
        "a coordinator's todos are its members' work"
    );
    assert!(own.continue_open_todos);
}

#[tokio::test]
async fn members_always_keep_task_and_their_inbox_but_subagents_get_what_they_list() {
    let mut fixture = fixture("Looks good.");
    let channel = create_channel(&fixture.hub, new_channel("site"))
        .await
        .unwrap();
    let member = add_member(&fixture, channel.coordinator, "reviewer");
    let subagent = spawn_under(&mut fixture, member).await;
    let workspace = lock(&fixture.hub.registry).data_dir().to_path_buf();
    let names = |agent: AgentId| -> Vec<String> {
        let (_, tools) = fixture.hub.agent_turn(agent, Some("reviewer"), &workspace);
        tools.into_iter().map(|t| t.name).collect()
    };

    let top = names(member);
    for tool in [
        "task",
        "send_to_agent",
        "list_agents",
        "get_agent_state",
        "list_models",
        "select_model",
        "read_file",
    ] {
        assert!(top.iter().any(|name| name == tool), "{tool}: {top:?}");
    }
    assert!(top
        .iter()
        .all(|name| name != "write_file" && name != "assign"));

    let below = names(subagent);
    assert!(below.iter().any(|name| name == "read_file"), "{below:?}");
    for tool in ["task", "send_to_agent", "list_agents", "assign"] {
        assert!(below.iter().all(|name| name != tool), "{tool}: {below:?}");
    }
}

#[tokio::test]
async fn a_members_cloud_turns_bring_its_prompt_and_turn_off_what_its_agent_leaves_out() {
    use crate::event_loop::modes::Permissions;
    use aura_ui::{ApprovalLevel, PermissionMode};
    let fixture = fixture("Looks good.");
    let channel = create_channel(&fixture.hub, new_channel("site"))
        .await
        .unwrap();
    let member = add_member(&fixture, channel.coordinator, "reviewer");

    let turn = fixture.hub.cloud_turn(member);
    let prompt = turn.system_prompt.unwrap_or_default();
    assert!(
        prompt.contains("<agent_definition name=\"reviewer\">"),
        "{prompt}"
    );
    assert!(prompt.contains("#site"), "its channel's block: {prompt}");
    assert!(
        prompt.ends_with("shows for each, not its code."),
        "how its machine reaches its peers: {prompt}"
    );
    assert!(!prompt.contains("plan mode"), "{prompt}");
    assert!(turn.tools_off.iter().any(|tool| tool == "write_file"));
    for kept in ["task", "send_to_agent", "list_agents", "read_file"] {
        assert!(
            turn.tools_off.iter().all(|tool| tool != kept),
            "{kept}: {:?}",
            turn.tools_off
        );
    }
    assert_eq!(turn.prompt, "", "the rest is the turn's own");

    fixture.hub.set_permissions(
        member,
        Permissions::new(PermissionMode::Plan, ApprovalLevel::Strict),
    );
    use aura_context_prompts::system::sections::plan_mode::{render, Build};
    let planning = fixture.hub.cloud_turn(member).system_prompt.unwrap();
    assert!(planning.contains(&render(Build::WhenAsked)), "{planning}");
    // While its task plans, the plan is built right after the turn instead.
    fixture.hub.factory_flows.assign(member);
    fixture.hub.factory_flows.begin(member);
    let planning = fixture.hub.cloud_turn(member).system_prompt.unwrap();
    assert!(planning.contains(&render(Build::RightAway)), "{planning}");
    assert!(!planning.contains("say \"implement\""), "{planning}");

    // An agent of the user's own with none of it leaves the node be.
    let own = lock(&fixture.hub.registry).active().agent_id();
    let plain = fixture.hub.cloud_turn(own);
    assert_eq!(plain.system_prompt, None);
    assert!(plain.tools_off.is_empty(), "{:?}", plain.tools_off);
}

fn assert_verification_rules(prompt: &str) {
    for rule in [
        "Assign routine verification to a member",
        "report what it observed",
        "A manual check is not by itself a reason to ask the user",
        "disposable fixture for checks that change state",
        "keep live channels and long-lived infrastructure read-only during verification",
        "first find out whether a member already has it",
        "Ask only for the missing user-only step",
    ] {
        assert!(prompt.contains(rule), "{rule}: {prompt}");
    }
}
