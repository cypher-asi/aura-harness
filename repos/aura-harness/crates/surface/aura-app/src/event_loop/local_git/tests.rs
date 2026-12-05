//! The hub side of the local git agent: which channels get a worker, the
//! worker's start, restart and stop, its answers, and who may ask.

use super::reports::{NoReport, Report};
use super::supervisor::{resolve, RepoGroup, Wanted};
use super::tool::LocalGitTool;
use super::worker::Job;
use super::{local_channels, LocalChannel, LocalGitDesk};
use crate::event_loop::channels::create_channel;
use crate::event_loop::subagents::tests::fixture;
use crate::event_loop::HubLink;
use crate::local_git::tests::{git, world, world_on};
use crate::local_git::{SyncKind, SyncState};
use aura_core_types::AgentId;
use aura_exec_tools::{Sandbox, Tool, ToolConfig, ToolContext};
use aura_store_db::NewChannel;
use aura_ui::events::{ChannelProjectView, ChannelSummary};
use serde_json::json;
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use tokio_util::sync::CancellationToken;

/// The notes a worker posts.
#[derive(Default)]
struct Heard(Mutex<Vec<String>>);

impl Report for Heard {
    fn note(&self, _: &[(String, AgentId)], text: String) {
        self.0.lock().unwrap().push(text);
    }
}

fn summary(id: &str, coordinator: AgentId, folder: Option<&str>) -> ChannelSummary {
    ChannelSummary {
        id: id.to_string(),
        coordinator_id: coordinator.to_hex(),
        project: folder.map(|folder| ChannelProjectView {
            folder: folder.to_string(),
            ..ChannelProjectView::default()
        }),
        ..ChannelSummary::default()
    }
}

#[test]
fn only_channels_whose_coordinator_runs_here_are_local() {
    let (here, cloud, bare) = (
        AgentId::generate(),
        AgentId::generate(),
        AgentId::generate(),
    );
    let archived = ChannelSummary {
        archived: true,
        ..summary("old", here, Some("/old"))
    };
    let summaries = [
        summary("site", here, Some("/repo")),
        summary("docs", cloud, Some("/repo")),
        summary("chat", bare, None),
        archived,
    ];
    let (local, why_not) = local_channels(&summaries, &HashSet::from([here, bare]));
    assert_eq!(
        local,
        [LocalChannel {
            channel_id: "site".to_string(),
            coordinator: here,
            folder: PathBuf::from("/repo"),
        }]
    );
    assert!(why_not[&cloud].contains("cloud machine"), "{why_not:?}");
    assert!(!why_not.contains_key(&bare), "no project, nothing to say");
}

#[tokio::test]
async fn a_repo_needs_git_and_an_origin() {
    let world = world();
    let (with_origin, plain, none) = (
        AgentId::generate(),
        AgentId::generate(),
        AgentId::generate(),
    );
    let plain_repo = tempfile::tempdir().unwrap();
    crate::local_git::tests::git(plain_repo.path(), &["init", "-q"]);
    let not_a_repo = tempfile::tempdir().unwrap();
    let channel = |coordinator: AgentId, folder: &Path| LocalChannel {
        channel_id: coordinator.to_hex(),
        coordinator,
        folder: folder.to_path_buf(),
    };
    let wanted = resolve(
        vec![
            channel(with_origin, &world.clone),
            channel(plain, plain_repo.path()),
            channel(none, not_a_repo.path()),
        ],
        HashMap::new(),
    )
    .await;
    assert_eq!(wanted.groups.len(), 1);
    let group = wanted.groups.values().next().unwrap();
    assert_eq!(group.repo.target, "main");
    assert_eq!(group.channels[0].1, with_origin);
    assert!(
        wanted.why_not[&plain].contains("origin"),
        "{:?}",
        wanted.why_not
    );
    assert!(
        wanted.why_not[&none].contains("no git repository"),
        "{:?}",
        wanted.why_not
    );
}

/// What makes `desk` run one worker on `world`'s clone for `coordinator`.
fn wanted_for(world: &crate::local_git::tests::World, coordinator: AgentId) -> Wanted {
    let group = RepoGroup {
        repo: world.repo(),
        channels: vec![("site".to_string(), coordinator)],
    };
    Wanted {
        groups: HashMap::from([(world.clone.join(".git"), group)]),
        ..Wanted::default()
    }
}

/// The state of `coordinator`'s checkout once its first check is done.
async fn first_state(desk: &LocalGitDesk, coordinator: AgentId) -> SyncState {
    let mut state = desk.watch(coordinator).unwrap();
    let first = state
        .wait_for(|state| state.kind != SyncKind::Starting)
        .await
        .unwrap()
        .clone();
    first
}

#[tokio::test]
async fn a_worker_syncs_on_start_and_on_request() {
    let world = world();
    let coordinator = AgentId::generate();
    let desk = LocalGitDesk::default();
    let heard = Arc::new(Heard::default());
    let report: Arc<dyn Report> = heard.clone();
    desk.apply(
        wanted_for(&world, coordinator),
        &report,
        &CancellationToken::new(),
    );
    assert_eq!(first_state(&desk, coordinator).await.kind, SyncKind::InSync);
    let line = desk.status_line(coordinator).unwrap();
    assert!(line.starts_with("- local git: in sync"), "{line}");

    let landed = world.land("b.txt", "new\n");
    let state = desk.ask(coordinator, Job::Sync).await.unwrap();
    assert_eq!(state.kind, SyncKind::InSync);
    assert_eq!(world.tip("main"), landed);
    let notes = heard.0.lock().unwrap().clone();
    assert!(
        notes.iter().any(|note| note.contains("fast-forwarded")),
        "{notes:?}"
    );
}

#[tokio::test]
async fn a_master_only_repo_is_followed_on_master() {
    let world = world_on("master");
    let coordinator = AgentId::generate();
    let channel = LocalChannel {
        channel_id: "grid".to_string(),
        coordinator,
        folder: world.clone.clone(),
    };
    let wanted = resolve(vec![channel], HashMap::new()).await;
    let group = wanted.groups.values().next().unwrap();
    assert_eq!(group.repo.target, "master");
    let desk = LocalGitDesk::default();
    let report: Arc<dyn Report> = Arc::new(NoReport);
    desk.apply(wanted, &report, &CancellationToken::new());
    let first = first_state(&desk, coordinator).await;
    assert_eq!(first.kind, SyncKind::InSync, "{first:?}");
    let landed = world.land("b.txt", "new\n");
    let state = desk.ask(coordinator, Job::Sync).await.unwrap();
    assert_eq!(state.kind, SyncKind::InSync, "{state:?}");
    assert_eq!(world.tip("master"), landed);
}

#[tokio::test]
async fn a_worker_sweeps_member_branches_no_live_member_owns_and_says_so() {
    let world = world();
    for branch in [
        "aura/agent-0214ba1b",
        "aura/reviewer-005f3098",
        "aura/tests-0f70e8ba",
    ] {
        git(&world.clone, &["branch", branch, "main"]);
    }
    let coordinator = AgentId::generate();
    let desk = LocalGitDesk::default();
    let heard = Arc::new(Heard::default());
    let report: Arc<dyn Report> = heard.clone();
    let wanted = Wanted {
        keep: HashSet::from(["aura/tests-0f70e8ba".to_string()]),
        ..wanted_for(&world, coordinator)
    };
    desk.apply(wanted, &report, &CancellationToken::new());
    first_state(&desk, coordinator).await;
    let listed = || git(&world.clone, &["branch", "--list", "aura/*"]);
    for _ in 0..200 {
        if !listed().contains("aura/agent-0214ba1b") {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(25)).await;
    }
    let left = listed();
    assert!(!left.contains("aura/agent-0214ba1b"), "{left}");
    assert!(!left.contains("aura/reviewer-005f3098"), "{left}");
    assert!(
        left.contains("aura/tests-0f70e8ba"),
        "a live member's stays: {left}"
    );
    for _ in 0..200 {
        if heard
            .0
            .lock()
            .unwrap()
            .iter()
            .any(|note| note.contains("deleted 2 member"))
        {
            return;
        }
        tokio::time::sleep(std::time::Duration::from_millis(25)).await;
    }
    panic!("no sweep note: {:?}", heard.0.lock().unwrap());
}

#[tokio::test]
async fn a_dead_worker_is_started_again_and_a_gone_channel_stops_it() {
    let world = world();
    let coordinator = AgentId::generate();
    let desk = LocalGitDesk::default();
    let report: Arc<dyn Report> = Arc::new(NoReport);
    let quit = CancellationToken::new();
    desk.apply(wanted_for(&world, coordinator), &report, &quit);
    first_state(&desk, coordinator).await;
    desk.kill_workers().await;

    desk.apply(wanted_for(&world, coordinator), &report, &quit);
    assert_eq!(
        desk.state_of(coordinator).unwrap().kind,
        SyncKind::InSync,
        "the new worker carries on the state"
    );
    let state = desk.ask(coordinator, Job::Sync).await.unwrap();
    assert_eq!(state.kind, SyncKind::InSync, "and answers");

    let gone = Wanted {
        why_not: HashMap::from([(coordinator, "you run on a cloud machine".to_string())]),
        ..Wanted::default()
    };
    desk.apply(gone, &report, &quit);
    assert_eq!(desk.status_line(coordinator), None);
    let why = desk.state_of(coordinator).unwrap_err();
    assert!(why.contains("cloud machine"), "{why}");
}

#[tokio::test]
async fn a_review_checkout_is_done_and_told() {
    let world = world();
    world.push_branch("aura/x-rus1", "x.txt");
    let coordinator = AgentId::generate();
    let desk = LocalGitDesk::default();
    let heard = Arc::new(Heard::default());
    let report: Arc<dyn Report> = heard.clone();
    desk.apply(
        wanted_for(&world, coordinator),
        &report,
        &CancellationToken::new(),
    );
    first_state(&desk, coordinator).await;
    let said = desk
        .ask(coordinator, |reply| {
            Job::Checkout("aura/x-rus1".to_string(), reply)
        })
        .await
        .unwrap();
    assert!(said.starts_with("checked out aura/x-rus1"), "{said}");
    assert_eq!(world.head_branch(), "aura/x-rus1");
    let state = desk.state_of(coordinator).unwrap();
    assert_eq!(state.reviewing.as_deref(), Some("aura/x-rus1"));
    let notes = heard.0.lock().unwrap().clone();
    assert!(
        notes
            .iter()
            .any(|note| note.starts_with("Local git: checked out")),
        "{notes:?}"
    );

    let refused = desk
        .ask(coordinator, |reply| {
            Job::Checkout("aura/none".to_string(), reply)
        })
        .await
        .unwrap_err();
    assert!(refused.contains("could not fetch"), "{refused}");
}

async fn call(tool: &LocalGitTool, caller: AgentId, args: serde_json::Value) -> (bool, String) {
    let sandbox = tempfile::tempdir().unwrap();
    let mut ctx = ToolContext::new(Sandbox::new(sandbox.path()).unwrap(), ToolConfig::default());
    ctx.caller_agent_id = Some(caller);
    let result = tool.execute(&ctx, args).await.unwrap();
    let said = format!(
        "{}{}",
        String::from_utf8_lossy(&result.stdout),
        String::from_utf8_lossy(&result.stderr)
    );
    (result.ok, said)
}

fn new_channel(slug: &str) -> NewChannel {
    NewChannel {
        slug: slug.to_string(),
        title: slug.to_string(),
        ..NewChannel::default()
    }
}

#[tokio::test]
async fn only_a_coordinator_asks_and_only_of_its_own_checkout() {
    let world = world();
    let fixture = fixture("unused");
    let site = create_channel(&fixture.hub, new_channel("site"))
        .await
        .unwrap();
    let docs = create_channel(&fixture.hub, new_channel("docs"))
        .await
        .unwrap();
    let desk = &fixture.hub.coordinated.local_git;
    let report: Arc<dyn Report> = Arc::new(NoReport);
    desk.apply(
        wanted_for(&world, site.coordinator),
        &report,
        &CancellationToken::new(),
    );
    first_state(desk, site.coordinator).await;
    let link = HubLink::default();
    link.set(&fixture.hub);
    let tool = LocalGitTool::new(link);
    let status = json!({"action": "status"});

    let (ok, why) = call(&tool, AgentId::generate(), status.clone()).await;
    assert!(!ok && why.contains("only a channel's coordinator"), "{why}");
    let (ok, why) = call(&tool, docs.coordinator, status.clone()).await;
    assert!(!ok && why.contains("no local git agent runs"), "{why}");
    let (ok, said) = call(&tool, site.coordinator, status).await;
    assert!(ok && said.contains("\"in_sync\""), "{said}");

    let now = crate::event_loop::channels::members_now(&fixture.hub, site.coordinator).unwrap();
    assert!(now.contains("- local git: in sync"), "{now}");
    assert_eq!(
        crate::event_loop::channels::members_now(&fixture.hub, docs.coordinator),
        None,
        "a coordinator with no worker and no members hears nothing"
    );
}
