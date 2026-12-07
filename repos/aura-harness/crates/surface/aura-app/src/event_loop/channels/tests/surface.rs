//! What members surface in their channel's chat: who is offered
//! `post_to_channel`, what a post may say, where it shows, and what the
//! coordinator and members are told about it.

use super::super::surface::{offer_tool, ChannelHubTools};
use super::super::*;
use super::support::{add_member, new_channel, spawn_under, store};
use crate::event_loop::subagents::tests::{fixture, Fixture};
use aura_engine_cloud::hub::HubIntegrations;
use aura_store_db::PostAuthor;
use aura_ui::events::ChannelCommand;

const TOOL: &str = "post_to_channel";

/// The texts of the channel posts sent to `agent`'s chat.
fn shown_in_chat(fixture: &mut Fixture, agent: AgentId) -> Vec<String> {
    let hex = agent.to_hex();
    fixture
        .take_commands()
        .into_iter()
        .filter_map(|command| match command {
            UiCommand::ForAgent { agent_id, command } if agent_id == hex => match *command {
                UiCommand::Channel(ChannelCommand::Post { post, .. }) => Some(post.text),
                _ => None,
            },
            _ => None,
        })
        .collect()
}

fn offered(fixture: &Fixture, agent: AgentId) -> bool {
    let mut tools = Vec::new();
    offer_tool(&fixture.hub, agent, &mut tools);
    tools.iter().any(|tool| tool.name == TOOL)
}

#[tokio::test]
async fn only_a_channels_members_are_offered_the_post_tool() {
    let mut fixture = fixture("unused");
    let channel = create_channel(&fixture.hub, new_channel("site"))
        .await
        .unwrap();
    let member = add_member(&fixture, channel.coordinator, "reviewer");
    let subagent = spawn_under(&mut fixture, member).await;
    let lead = add_member(
        &fixture,
        channel.coordinator,
        crate::agent_definitions::LEAD_DEFINITION,
    );
    assert!(offered(&fixture, member));
    assert!(
        !offered(&fixture, channel.coordinator),
        "it writes in its own chat"
    );
    assert!(!offered(&fixture, lead), "a lead reports to its boss");
    assert!(!offered(&fixture, subagent), "it reports to its member");
}

#[tokio::test]
async fn a_members_post_shows_under_its_name_in_the_channel_chat() {
    let mut fixture = fixture("unused");
    let channel = create_channel(&fixture.hub, new_channel("site"))
        .await
        .unwrap();
    let member = add_member(&fixture, channel.coordinator, "reviewer");
    fixture.drain_commands();
    let tools = ChannelHubTools::new(&fixture.hub, std::sync::Weak::new());
    assert_eq!(tools.tools_for(&member.to_hex()).len(), 1);
    let text = "Blocked: the staging deploy needs a GitHub token nobody has.";
    let args = serde_json::json!({"kind": "blocker", "text": text});
    let said = tools.call(&member.to_hex(), TOOL, args).await.unwrap();
    assert!(said["posted"].as_str().unwrap().contains(text), "{said}");

    let posts = store(&fixture).posts(&channel.id, None).unwrap();
    let [post] = posts.as_slice() else {
        panic!("one post: {posts:?}")
    };
    assert_eq!(post.author, PostAuthor::Agent(member));
    assert_eq!(post.text, text);
    assert_eq!(shown_in_chat(&mut fixture, channel.coordinator), [text]);
}

#[tokio::test]
async fn progress_repeats_and_non_members_are_refused_with_a_reason() {
    let fixture = fixture("unused");
    let channel = create_channel(&fixture.hub, new_channel("site"))
        .await
        .unwrap();
    let member = add_member(&fixture, channel.coordinator, "reviewer");
    let tools = ChannelHubTools::new(&fixture.hub, std::sync::Weak::new());
    let post = |agent: AgentId, kind: &str, text: &str| {
        let args = serde_json::json!({"kind": kind, "text": text});
        let tools = &tools;
        async move { tools.call(&agent.to_hex(), TOOL, args).await }
    };
    let progress = post(member, "finding", "Still working on the footer.").await;
    assert!(progress.unwrap_err().contains("progress"));
    let kind = post(member, "progress", "Footer half done.").await;
    assert!(kind.unwrap_err().contains("kind is one of"));
    let news = "I picked Postgres over SQLite, as the plan recommends.";
    assert!(post(member, "decision", news).await.is_ok());
    let again = post(member, "decision", news).await;
    assert!(again.unwrap_err().contains("already posted"));
    let coordinator = post(channel.coordinator, "decision", "Footer goes first.").await;
    assert!(coordinator
        .unwrap_err()
        .contains("only a channel's members"));
    assert!(tools.tools_for(&channel.coordinator.to_hex()).is_empty());
    assert_eq!(store(&fixture).posts(&channel.id, None).unwrap().len(), 1);
}

/// A cloud hub over a fake provider with `member` placed on a machine
/// working in GitHub repository `acme/old`.
fn placed_cloud(
    fixture: &Fixture,
    member: &str,
    dir: &std::path::Path,
) -> (
    std::sync::Arc<aura_engine_cloud::hub::CloudHub>,
    aura_engine_cloud::FakeProvider,
) {
    let fake = aura_engine_cloud::FakeProvider::new();
    fake.insert_machine(aura_engine_cloud::provider::MachineInfo {
        id: "m-1".into(),
        name: "fake-member".into(),
        status: aura_engine_cloud::provider::MachineStatus::Running,
        region: String::new(),
        vcpu: 2,
        memory_bytes: 4 << 30,
        disk_bytes: 20 << 30,
        domain: "http://127.0.0.1:9".into(),
        public_ip: String::new(),
        ssh_port: 0,
        isolated: false,
        labels: std::collections::BTreeMap::new(),
        source: None,
        created_ms: 0,
        boot_ms: 0,
        last_connected_ms: 0,
    });
    let cloud = aura_engine_cloud::hub::CloudHub::new(
        aura_config::CloudConfig::defaults(),
        fixture.records.clone(),
        dir.to_path_buf(),
        std::sync::Arc::new(fake.clone()),
        aura_engine_cloud::snapshots::AuraBinary::Installed,
    )
    .unwrap();
    let placement = serde_json::from_value(serde_json::json!({
        "zns": "0://member", "name": "reviewer", "project": "site",
        "project_dir": dir, "machine": "fake-member",
        "repo": {"owner": "acme", "name": "old"}
    }))
    .unwrap();
    aura_engine_cloud::hub::test_support::insert_placement(&cloud, member.to_string(), placement);
    (cloud, fake)
}

#[tokio::test]
async fn refresh_uses_the_link_member_and_accepts_only_a_repository_name() {
    let fixture = fixture("unused");
    let channel = create_channel(&fixture.hub, new_channel("site"))
        .await
        .unwrap();
    let member = add_member(&fixture, channel.coordinator, "reviewer").to_hex();
    let tools = ChannelHubTools::new(&fixture.hub, std::sync::Weak::new());
    let refresh = "refresh_repository";
    for args in [
        serde_json::json!({"candidate":"acme/new", "agent":member}),
        serde_json::json!({"candidate":"acme/new", "workspace":"/tmp"}),
        serde_json::json!({"candidate":"https://github.com/acme/new"}),
        serde_json::json!({"candidate":"../new"}),
    ] {
        assert!(tools
            .call(&member, refresh, args)
            .await
            .unwrap_err()
            .contains("expected"));
    }
    let valid = serde_json::json!({"candidate":"acme/new"});
    assert!(tools
        .call(&channel.coordinator.to_hex(), refresh, valid.clone())
        .await
        .unwrap_err()
        .contains("only a channel member"));
    // A real dispatcher over a fake provider: the valid call must reach the
    // hub's pinned-ID check, not an integration or a local node command.
    let dir = tempfile::tempdir().unwrap();
    let (cloud, _) = placed_cloud(&fixture, &member, dir.path());
    let tools = ChannelHubTools::new(&fixture.hub, std::sync::Arc::downgrade(&cloud));
    let spec = tools
        .tools_for(&member)
        .into_iter()
        .find(|t| t.name == refresh)
        .unwrap();
    assert!(!spec.read_only);
    assert!(spec.node_transfer.is_none());
    assert!(tools
        .call(&member, refresh, valid)
        .await
        .unwrap_err()
        .contains("verified repository ID"));
}

/// The agent's `refresh_repository` and Info → Project's edit go through
/// one verified update: once the user confirmed the id, a member renames
/// the repository again by name alone, and a name of another repository
/// is refused.
#[tokio::test]
async fn a_member_refreshes_a_confirmed_repository_and_never_another() {
    use aura_engine_cloud::github::{FakeRepoTokens, RepoRef};
    let fixture = fixture("unused");
    let channel = create_channel(&fixture.hub, new_channel("site"))
        .await
        .unwrap();
    let member = add_member(&fixture, channel.coordinator, "reviewer").to_hex();
    let dir = tempfile::tempdir().unwrap();
    let (cloud, fake) = placed_cloud(&fixture, &member, dir.path());
    let ran = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
    let seen = std::sync::Arc::clone(&ran);
    fake.on_exec(std::sync::Arc::new(move |machine, command, _| {
        seen.lock()
            .unwrap()
            .push((machine.to_string(), command.to_string()));
        aura_engine_cloud::ExecOutput::default()
    }));
    let repo = |name: &str| RepoRef::from_full_name(&format!("acme/{name}")).unwrap();
    let tokens = std::sync::Arc::new(FakeRepoTokens::new("aura-agents"));
    tokens.install_id(&repo("new"), 7, "ghs_new", u64::MAX);
    tokens.install_id(&repo("newer"), 7, "ghs_newer", u64::MAX);
    tokens.install_id(&repo("other"), 8, "ghs_other", u64::MAX);
    cloud.set_repo_tokens(Some(tokens));
    cloud
        .refresh_project_repository(&repo("old"), &repo("new"), Some(7))
        .await
        .expect("the user confirms the id once");
    let tools = ChannelHubTools::new(&fixture.hub, std::sync::Arc::downgrade(&cloud));
    let call = |name: &str| {
        let args = serde_json::json!({"candidate": format!("acme/{name}")});
        tools.call(&member, "refresh_repository", args)
    };
    assert_eq!(
        call("newer").await.unwrap(),
        serde_json::json!({"canonical": "acme/newer", "repository_id": 7})
    );
    assert!(call("other").await.is_err());
    let binding = cloud.project_repository_binding(&repo("old")).await;
    assert_eq!(binding.unwrap().unwrap().canonical, repo("newer"));
    let ran = ran.lock().unwrap();
    let (machine, command) = ran.last().unwrap();
    assert_eq!(machine, "fake-member", "the member's own clone is updated");
    assert!(command.contains("git remote set-url origin 'https://github.com/acme/newer.git'"));
}

#[tokio::test]
async fn members_and_the_coordinator_are_told_who_posts_what() {
    let fixture = fixture("unused");
    let channel = create_channel(&fixture.hub, new_channel("site"))
        .await
        .unwrap();
    let member = add_member(&fixture, channel.coordinator, "reviewer");
    let prompt = channel_prompt(&fixture.hub, member).unwrap();
    assert!(
        prompt.contains("posted in the channel under your name"),
        "{prompt}"
    );
    assert!(
        prompt.contains("`post_to_channel`, once per event"),
        "{prompt}"
    );
    assert!(prompt.contains("Never post progress, status, tool output or logs"));

    let rules = super::super::prompt::COORDINATOR_RULES;
    assert!(rules.contains("Never repeat what a member posted."));
    assert!(!rules.contains("What you write goes to the channel: results"));
}
