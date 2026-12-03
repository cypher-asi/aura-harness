//! Channel summaries, prompts naming the project, updates and archiving.

use super::super::*;
use super::support::{
    add_member, edit, new_channel, new_channel_in, spawn_under, store, summary_of,
};
use crate::event_loop::subagents::tests::{fixture, request};
use crate::event_loop::tests::support::open_project;
use aura_ui::UiCommand;

#[tokio::test]
async fn summaries_list_the_coordinator_first_with_its_agents_beside_it() {
    let mut fixture = fixture("Looks good.");
    let channel = create_channel(&fixture.hub, new_channel("site"))
        .await
        .unwrap();
    let agent = fixture
        .dispatcher
        .dispatch(request(channel.coordinator, "reviewer", "Review the diff"))
        .await
        .unwrap()
        .child_agent_id
        .unwrap();
    // The spawn refreshed the agent list, and the channels with it.
    let sent = fixture.take_commands();
    assert!(
        sent.iter().any(|c| matches!(
            c,
            UiCommand::SetChannels(list)
                if list.iter().any(|s| s.members.iter().any(|m| m.id == agent.to_hex()))
        )),
        "no SetChannels with the spawned member"
    );

    let summaries = channel_summaries(&fixture.hub).await.unwrap();
    assert_eq!(summaries.len(), 1);
    let summary = &summaries[0];
    assert_eq!(summary.id, channel.id);
    assert_eq!(summary.slug, "site");
    assert_eq!(summary.title, "Website relaunch");
    assert_eq!(summary.coordinator_id, channel.coordinator.to_hex());
    assert!(!summary.archived);
    let members: Vec<(String, usize)> = summary
        .members
        .iter()
        .map(|m| (m.id.clone(), m.depth))
        .collect();
    // The system members come last: no merge queue is open, so only the
    // supervisor.
    let supervisor = aura_ui::events::SystemMember::Supervisor;
    assert_eq!(
        members,
        [
            (channel.coordinator.to_hex(), 0),
            (agent.to_hex(), 0),
            (supervisor.row_id(&channel.id), 0),
        ]
    );
    assert_eq!(summary.members[2].system, Some(supervisor));
    // Member rows are the Agents panel's rows: named and coded the same.
    let registry = lock(&fixture.hub.registry);
    let child = registry.find(agent).unwrap();
    assert_eq!(summary.members[1].name, child.display_name());
    assert_eq!(summary.members[1].code, child.code);
}

/// The ids of `members` but the system members, in order.
fn ids(members: &[AgentSummary]) -> Vec<String> {
    (members.iter())
        .filter(|member| member.system.is_none())
        .map(|member| member.id.clone())
        .collect()
}

#[tokio::test]
async fn an_archived_coordinator_is_still_listed_and_other_archived_members_move_to_the_archive() {
    let fixture = fixture("unused");
    let dir = tempfile::TempDir::new().unwrap();
    let (project_id, _) = open_project(&fixture.hub, dir.path());
    let channel = create_channel(&fixture.hub, new_channel_in("site", &project_id))
        .await
        .unwrap();
    let first = add_member(&fixture, channel.coordinator, "tests");
    let kept = add_member(&fixture, channel.coordinator, "reviewer");
    let last = add_member(&fixture, channel.coordinator, "tests");
    {
        let mut registry = lock(&fixture.hub.registry);
        registry.archive(last).unwrap();
        registry.archive(first).unwrap();
        registry.archive(channel.coordinator).unwrap();
    }

    let summaries = channel_summaries(&fixture.hub).await.unwrap();
    let summary = summary_of(&summaries, &channel.id).unwrap();
    assert_eq!(
        ids(&summary.members),
        [channel.coordinator.to_hex(), kept.to_hex()]
    );
    assert_eq!(
        ids(&summary.archived_members),
        [first.to_hex(), last.to_hex()],
        "in the order they joined, the newest last"
    );
    assert!(summary.archived_members.iter().all(|m| m.depth == 0));
}

#[tokio::test]
async fn an_archived_members_subagents_go_with_it_and_the_coordinator_no_longer_sees_it() {
    let mut fixture = fixture("Looks good.");
    let channel = create_channel(&fixture.hub, new_channel("site"))
        .await
        .unwrap();
    let kept = add_member(&fixture, channel.coordinator, "reviewer");
    let done = add_member(&fixture, channel.coordinator, "tests");
    let subagent = spawn_under(&mut fixture, done).await;
    lock(&fixture.hub.registry).archive(done).unwrap();
    fixture.take_commands();

    let summaries = channel_summaries(&fixture.hub).await.unwrap();
    let summary = summary_of(&summaries, &channel.id).unwrap();
    assert_eq!(
        ids(&summary.members),
        [channel.coordinator.to_hex(), kept.to_hex()],
        "no row for the subagent of an archived member"
    );
    assert_eq!(ids(&summary.archived_members), [done.to_hex()]);
    assert!(!ids(&summary.archived_members).contains(&subagent.to_hex()));

    let code = |agent: AgentId| {
        lock(&fixture.hub.registry)
            .find(agent)
            .unwrap()
            .code
            .clone()
    };
    let (done_code, kept_code) = (code(done).unwrap(), code(kept).unwrap());
    let prompt = channel_prompt(&fixture.hub, channel.coordinator).unwrap();
    assert!(prompt.contains(&kept_code), "{prompt}");
    assert!(!prompt.contains(&done_code), "{prompt}");
    let now = members_now(&fixture.hub, channel.coordinator).unwrap();
    assert!(
        now.contains(&kept_code) && !now.contains(&done_code),
        "{now}"
    );
}

#[tokio::test]
async fn summaries_and_the_coordinator_prompt_name_the_channel_project() {
    let fixture = fixture("unused");
    let dir = tempfile::TempDir::new().unwrap();
    let (project_id, folder) = open_project(&fixture.hub, dir.path());
    let name = lock(&fixture.hub.registry)
        .project(&project_id)
        .unwrap()
        .name();
    let projected = create_channel(&fixture.hub, new_channel_in("site", &project_id))
        .await
        .unwrap();
    let plain = create_channel(&fixture.hub, new_channel("docs"))
        .await
        .unwrap();

    let summaries = channel_summaries(&fixture.hub).await.unwrap();
    let project = summary_of(&summaries, &projected.id)
        .unwrap()
        .project
        .unwrap();
    assert_eq!(project.id, project_id);
    assert_eq!(project.name, name);
    assert_eq!(project.folder, folder.display().to_string());
    assert_eq!(summary_of(&summaries, &plain.id).unwrap().project, None);

    let prompt = channel_prompt(&fixture.hub, projected.coordinator).unwrap();
    assert!(
        prompt.contains(&format!(
            "Project: {name} ({}). The channel's agents work there.",
            folder.display()
        )),
        "{prompt}"
    );
    let prompt = channel_prompt(&fixture.hub, plain.coordinator).unwrap();
    assert!(
        prompt.contains("Project: none. The channel's agents work in its own folder."),
        "{prompt}"
    );
}

#[tokio::test]
async fn updated_channels_show_their_new_title_and_archived_ones_leave_the_list() {
    let fixture = fixture("unused");
    let site = create_channel(&fixture.hub, new_channel("site"))
        .await
        .unwrap();
    let docs = create_channel(&fixture.hub, new_channel("docs"))
        .await
        .unwrap();

    update_channel(&fixture.hub, &site.id, edit("  ", "New plan.", None))
        .await
        .unwrap();
    let summary = summary_of(&channel_summaries(&fixture.hub).await.unwrap(), &site.id).unwrap();
    assert_eq!(summary.title, "Website relaunch", "a blank title is kept");
    assert_eq!(summary.description, "New plan.");

    archive_channel(&fixture.hub, &site.id).await.unwrap();
    let ids: Vec<String> = channel_summaries(&fixture.hub)
        .await
        .unwrap()
        .into_iter()
        .map(|s| s.id)
        .collect();
    assert_eq!(ids, [docs.id]);
    let error = open_channel_record(&fixture.hub, &site.id)
        .await
        .unwrap_err();
    assert!(format!("{error:#}").contains("archived"), "{error:#}");
}

#[tokio::test]
async fn archived_channels_cannot_be_changed() {
    let fixture = fixture("unused");
    let channel = create_channel(&fixture.hub, new_channel("site"))
        .await
        .unwrap();
    archive_channel(&fixture.hub, &channel.id).await.unwrap();
    let error = update_channel(&fixture.hub, &channel.id, edit("New", "", None))
        .await
        .unwrap_err();
    assert!(format!("{error:#}").contains("archived"), "{error:#}");
    assert_eq!(
        store(&fixture).get(&channel.id).unwrap().unwrap().title,
        channel.title
    );
}
