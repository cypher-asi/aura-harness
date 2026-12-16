//! A coordinator's replace of a member's machine, run against fake boxd:
//! the old machine goes and a fresh one is asked for, the member keeping
//! its identity, record and owed reports; unsaved work refuses it; the
//! replace counts for the rate limit.

use super::replace::ReplaceJob;
use super::*;
use crate::cloud::hub::test_support as hooks;
use crate::cloud::hub::PlacedAgent;
use crate::event_loop::channels::{add_agent, create_channel};
use crate::event_loop::coordinator_view::machines::desk::{ReplaceAnswer, ReplaceAsk, Replacer};
use crate::event_loop::inbox::{assign, AssignArgs};
use crate::event_loop::subagents::tests::{fixture, Fixture};
use aura_engine_cloud::fleet::CLAIM_COMMAND;
use aura_engine_cloud::snapshots::AuraBinary;
use aura_engine_cloud::{ExecOutput, FakeProvider, MachineInfo, MachineStatus};
use aura_store_db::{NewChannel, ReadStore};
use std::time::Instant;
use tokio::sync::oneshot;

const MACHINE: &str = "aura-rus200-41a7";
const CLEAN: &str = "@@aura-unpushed@@\n";

/// A channel whose member owes its coordinator a report and runs on
/// [`MACHINE`], whose shell answers the unsaved-work read with `probe`.
struct World {
    fixture: Fixture,
    cloud: Arc<CloudHub>,
    fake: FakeProvider,
    coordinator: AgentId,
    member: AgentId,
    channel_id: String,
    _cloud_dir: tempfile::TempDir,
}

async fn world(probe: &'static str) -> World {
    let mut fixture = fixture("unused");
    let _notices = fixture.hub.take_notices();
    let channel = create_channel(
        &fixture.hub,
        NewChannel {
            slug: "site".into(),
            title: "site".into(),
            ..NewChannel::default()
        },
    )
    .await
    .unwrap();
    let member = add_agent(&fixture.hub, channel.coordinator, "reviewer")
        .unwrap()
        .agent_id();
    let code = lock(&fixture.hub.registry)
        .find(member)
        .unwrap()
        .code
        .clone();
    let args = AssignArgs {
        attachments: None,
        to: Some(code.unwrap_or_else(|| member.to_hex())),
        agent: None,
        subject: "Check the footer".into(),
        prompt: "Check the footer links.".into(),
        todo_id: None,
        withdraw: false,
        fresh: None,
        placement: None,
        delivery: None,
        plan_only: false,
    };
    assign(&fixture.hub, channel.coordinator, args)
        .await
        .unwrap();
    fixture.drain_commands();
    let (cloud, fake, cloud_dir) = placed_hub(member, probe).await;
    World {
        fixture,
        cloud,
        fake,
        coordinator: channel.coordinator,
        member,
        channel_id: channel.id,
        _cloud_dir: cloud_dir,
    }
}

/// A cloud hub on fake boxd with `agent` placed on [`MACHINE`].
async fn placed_hub(
    agent: AgentId,
    probe: &'static str,
) -> (Arc<CloudHub>, FakeProvider, tempfile::TempDir) {
    let dir = tempfile::tempdir().unwrap();
    let store: Arc<dyn aura_store_db::Store> =
        Arc::new(aura_store_db::RocksStore::open(dir.path().join("db"), false).unwrap());
    let fake = FakeProvider::new();
    let cloud = CloudHub::new(
        aura_config::CloudConfig::defaults(),
        store,
        dir.path().join("cloud"),
        Arc::new(fake.clone()),
        AuraBinary::Installed,
    )
    .unwrap();
    fake.on_exec(Arc::new(move |_, command, _| {
        if command.contains("git status --porcelain") {
            return ExecOutput {
                exit_code: 0,
                stdout: probe.as_bytes().to_vec(),
                stderr: Vec::new(),
            };
        }
        // Like RUS200's: the shell answers, the node refuses connections.
        if command == CLAIM_COMMAND || command.contains("127.0.0.1:8080") {
            return ExecOutput {
                exit_code: 7,
                stdout: Vec::new(),
                stderr: b"Connection refused (os error 111)".to_vec(),
            };
        }
        ExecOutput::default()
    }));
    fake.insert_machine(machine());
    let hex = agent.to_hex();
    let project = dir.path().join("project");
    std::fs::create_dir_all(&project).unwrap();
    cloud
        .fleet()
        .adopt(&hex, "0://member", "p1", MACHINE, ("", Vec::new()), None)
        .await
        .unwrap();
    hooks::insert_placement(&cloud, hex, placement(project));
    (cloud, fake, dir)
}

fn machine() -> MachineInfo {
    MachineInfo {
        id: "m-200".into(),
        name: MACHINE.into(),
        status: MachineStatus::Running,
        region: String::new(),
        vcpu: 2,
        memory_bytes: 4 << 30,
        disk_bytes: 20 << 30,
        domain: "http://127.0.0.1:9".into(),
        public_ip: String::new(),
        ssh_port: 0,
        isolated: false,
        shared: false,
        labels: std::collections::BTreeMap::new(),
        source: None,
        created_ms: 0,
        boot_ms: 0,
        last_connected_ms: 0,
    }
}

fn placement(project_dir: PathBuf) -> PlacedAgent {
    PlacedAgent {
        zns: "0://member".into(),
        name: "reviewer".into(),
        code: None,
        project: "p1".into(),
        project_dir,
        machine: MACHINE.into(),
        region: None,
        owner: None,
        owner_name: None,
        branch: None,
        repo: None,
        fetched_tip: None,
        children: Vec::new(),
        turn: None,
        slept_ms: None,
    }
}

impl World {
    /// Run a replace of the member as the loop would after its checks;
    /// what the tool is answered.
    async fn replace(&self, accept_loss: bool) -> ReplaceAnswer {
        let coordinator = Replacer::Coordinator {
            id: self.coordinator,
            name: "COO2".into(),
            channel_id: self.channel_id.clone(),
        };
        self.replace_by(coordinator, accept_loss).await
    }

    /// [`Self::replace`] asked by `by`.
    async fn replace_by(&self, by: Replacer, accept_loss: bool) -> ReplaceAnswer {
        let (commands, mut shown) = tokio::sync::mpsc::channel(4096);
        tokio::spawn(async move { while shown.recv().await.is_some() {} });
        let shared = Arc::new(Shared::default());
        let (reply, answer) = oneshot::channel();
        let job = ReplaceJob {
            hub: Arc::clone(&self.cloud),
            agents: Arc::clone(&self.fixture.hub),
            commands,
            shared: Arc::clone(&shared),
            request: self.request(),
            workspace: None,
            mark: MoveMark::take(&shared, self.member),
            ask: ReplaceAsk {
                member: self.member,
                member_name: "RUS200".into(),
                by,
                reason: "every claim ends with connection refused".into(),
                accept_loss,
                reply,
            },
        };
        tokio::time::timeout(Duration::from_secs(120), job.run())
            .await
            .expect("the replace ends");
        assert!(
            !shared.moving.lock().contains(&self.member),
            "the mark went"
        );
        answer.await.unwrap()
    }

    fn request(&self) -> PlaceRequest {
        PlaceRequest {
            agent: self.member,
            agent_zns: "0://member".into(),
            name: "reviewer".into(),
            code: Some("RUS200".into()),
            project_id: "p1".into(),
            project_dir: self._cloud_dir.path().join("project"),
            build_command: None,
            fork_from: None,
            model: None,
            owner: aura_core_auth::Owner::Local,
            owner_name: None,
            clean: true,
        }
    }

    /// How many posts the member's channel has.
    fn posts(&self) -> usize {
        let channels = self.fixture.hub.channels.as_ref().unwrap();
        channels.posts(&self.channel_id, None).unwrap().len()
    }

    fn head(&self) -> u64 {
        self.fixture.records.get_head_seq(self.member).unwrap_or(0)
    }
}

#[tokio::test]
async fn a_clean_member_gets_a_fresh_machine_and_keeps_who_it_is() {
    let world = world(CLEAN).await;
    let owed = world.fixture.hub.inbox.owed_by(world.member);
    assert!(owed > 0, "the member owes its coordinator a report");
    let head = world.head();
    let name = lock(&world.fixture.hub.registry)
        .find(world.member)
        .unwrap()
        .name
        .clone();

    let answer = world.replace(false).await;

    let ReplaceAnswer::Started { machine, unsaved } = answer else {
        panic!("refused: {answer:?}");
    };
    assert_eq!(machine, MACHINE);
    assert!(unsaved.is_clean());
    assert!(
        world.fake.machine(MACHINE).is_none(),
        "the stuck machine is gone"
    );
    assert!(
        world
            .fake
            .calls()
            .iter()
            .any(|call| call.starts_with("Create")),
        "a fresh machine is asked for: {:?}",
        world.fake.calls()
    );
    let registry = lock(&world.fixture.hub.registry);
    let kept = registry.find(world.member).expect("the same agent");
    assert_eq!(kept.name, name);
    drop(registry);
    assert_eq!(
        world.fixture.hub.inbox.owed_by(world.member),
        owed,
        "owed reports kept"
    );
    assert_eq!(world.head(), head, "its record kept");
    assert!(
        world
            .fixture
            .hub
            .coordinated
            .machines
            .may_replace(world.member, Instant::now())
            .is_err(),
        "not again within the hour"
    );
}

#[tokio::test]
async fn unsaved_work_refuses_the_replace_and_comes_back_listed() {
    let world = world(" M src/lib.rs\n@@aura-unpushed@@\n1a2b3c4 wip\n").await;

    let answer = world.replace(false).await;

    let ReplaceAnswer::Refused { why, unsaved } = answer else {
        panic!("started: {answer:?}");
    };
    assert!(why.contains("accept_loss"), "{why}");
    let unsaved = unsaved.expect("the list");
    assert_eq!(unsaved.uncommitted, [" M src/lib.rs"]);
    assert_eq!(unsaved.unpushed, ["1a2b3c4 wip"]);
    assert!(world.fake.machine(MACHINE).is_some(), "the machine is kept");
    assert!(world.cloud.is_placed(world.member));
    assert!(
        world
            .fixture
            .hub
            .coordinated
            .machines
            .may_replace(world.member, Instant::now())
            .is_ok(),
        "a refusal doesn't count for the rate limit"
    );
}

#[tokio::test]
async fn accepted_loss_replaces_a_machine_holding_work() {
    let world = world(" M src/lib.rs\n@@aura-unpushed@@\n").await;
    let answer = world.replace(true).await;
    let ReplaceAnswer::Started { unsaved, .. } = answer else {
        panic!("refused: {answer:?}");
    };
    assert_eq!(
        unsaved.uncommitted,
        [" M src/lib.rs"],
        "what was lost is named"
    );
    assert!(world.fake.machine(MACHINE).is_none());
}

#[tokio::test]
async fn the_users_replace_swaps_a_clean_machine_and_posts_to_no_channel() {
    let world = world(CLEAN).await;
    let posts = world.posts();
    let answer = world.replace_by(Replacer::User, false).await;
    assert!(
        matches!(answer, ReplaceAnswer::Started { .. }),
        "{answer:?}"
    );
    assert!(
        world.fake.machine(MACHINE).is_none(),
        "the old machine is gone"
    );
    assert_eq!(world.posts(), posts, "only the agent's chat hears of it");
}

#[tokio::test]
async fn the_users_replace_refuses_unsaved_work_and_lists_it() {
    let world = world(" M src/lib.rs\n@@aura-unpushed@@\n1a2b3c4 wip\n").await;
    let answer = world.replace_by(Replacer::User, false).await;
    let ReplaceAnswer::Refused { why, unsaved } = answer else {
        panic!("started: {answer:?}");
    };
    assert!(world.fake.machine(MACHINE).is_some(), "the machine is kept");
    let note = super::user_replace::refusal_note(&why, unsaved.as_ref());
    for part in [
        "Uncommitted files (1):",
        "- M src/lib.rs",
        "Unpushed commits (1):",
        "- 1a2b3c4 wip",
    ] {
        assert!(note.contains(part), "{part}:\n{note}");
    }
    assert!(
        !note.contains("accept_loss"),
        "no tool talk for the user: {note}"
    );
}

#[tokio::test]
async fn an_immediate_restore_reports_the_failure_on_the_machine() {
    use crate::event_loop::{checkpoints, coordinator_view::work::restore_next};
    use aura_exec_tools::git_tool::checkpoint::{Report, Restore, RestoreState};

    let world = world(CLEAN).await;
    let why = "the checkpoint could not be applied";
    let report = Report::Restore(Restore::only(RestoreState::Failed, why)).line();
    world.fake.on_exec(Arc::new(move |_, _, _| ExecOutput {
        exit_code: 0,
        stdout: report.as_bytes().to_vec(),
        stderr: Vec::new(),
    }));
    checkpoints::attach_cloud(&world.fixture.hub, &world.cloud);
    assert_eq!(restore_next(&world.fixture.hub, world.member).await, why);
}
