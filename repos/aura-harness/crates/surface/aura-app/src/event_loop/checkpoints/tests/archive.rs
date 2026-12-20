//! A coordinator archives a member whose VM the provider couldn't find:
//! it goes ahead without the user, and says what couldn't be saved.

use crate::event_loop::channels::{add_agent, create_channel};
use crate::event_loop::checkpoints::{attach_cloud, work_json};
use crate::event_loop::coordinator_view::members::{ManageMembersTool, MemberAction};
use crate::event_loop::subagents::lock;
use crate::event_loop::subagents::tests::fixture;
use crate::event_loop::HubLink;
use aura_core_types::AgentId;
use aura_engine_cloud::hub::{test_support, CloudHub};
use aura_engine_cloud::snapshots::AuraBinary;
use aura_engine_cloud::{ExecOutput, FakeProvider, MachineInfo, MachineStatus};
use aura_exec_tools::git_tool::checkpoint::{Report, Saved};
use aura_exec_tools::{Sandbox, Tool, ToolConfig, ToolContext};
use aura_store_db::{NewChannel, PostAuthor, RocksStore};
use serde_json::json;
use std::path::Path;
use std::sync::Arc;

const VM: &str = "aura-reviewer-abcd";

/// The placement still exists locally, even though its VM doesn't.
fn missing_vm(root: &Path, member: AgentId) -> (Arc<CloudHub>, FakeProvider) {
    let fake = FakeProvider::new();
    let binary = root.join("aura-linux");
    std::fs::write(&binary, b"test cloud build").unwrap();
    let cloud = CloudHub::new(
        aura_config::CloudConfig::defaults(),
        Arc::new(RocksStore::open(root.join("db"), false).unwrap()),
        root.join("cloud"),
        Arc::new(fake.clone()),
        AuraBinary::Upload(binary),
    )
    .unwrap();
    let placed = serde_json::from_value(json!({
        "name": "reviewer", "zns": "0://reviewer", "project": "p1",
        "project_dir": root, "machine": VM
    }))
    .unwrap();
    test_support::insert_placement(&cloud, member.to_hex(), placed);
    (cloud, fake)
}

/// Once reachable, the installed CLI needs the side build to checkpoint.
fn return_old_vm(fake: &FakeProvider, saved: &Saved) {
    fake.insert_machine(MachineInfo {
        id: "m-reviewer".into(),
        name: VM.into(),
        status: MachineStatus::Running,
        region: String::new(),
        vcpu: 2,
        memory_bytes: 0,
        disk_bytes: 0,
        domain: String::new(),
        public_ip: String::new(),
        ssh_port: 0,
        isolated: false,
        shared: false,
        labels: Default::default(),
        source: None,
        created_ms: 0,
        boot_ms: 0,
        last_connected_ms: 0,
    });
    let report = Report::Saved(saved.clone()).line();
    fake.on_exec(Arc::new(move |_, command, _| {
        let mut out = ExecOutput::default();
        if command.contains("/usr/local/bin/aura node checkpoint") {
            out.exit_code = 2;
            out.stderr = b"error: unrecognized subcommand 'checkpoint'".to_vec();
        } else if command.starts_with("test -x ") {
            out.exit_code = 1;
        } else if command.contains("/var/tmp/aura-checkpoint-")
            && command.contains("node checkpoint")
        {
            out.stdout = report.as_bytes().to_vec();
        }
        out
    }));
}

async fn channel_members(hub: &crate::event_loop::subagents::AgentHub) -> (AgentId, AgentId) {
    let channel = create_channel(
        hub,
        NewChannel {
            slug: "site".into(),
            title: "site".into(),
            ..NewChannel::default()
        },
    )
    .await
    .unwrap();
    let member = add_agent(hub, channel.coordinator, "reviewer")
        .unwrap()
        .agent_id();
    (channel.coordinator, member)
}

/// The archive went ahead and its answer names what it left on the VM.
fn assert_archived_unread(stdout: &[u8]) {
    let said = String::from_utf8_lossy(stdout);
    for part in [
        "archived; not saved:",
        VM,
        "not found",
        "couldn't be read",
        "copied home next",
    ] {
        assert!(said.contains(part), "{part}: {said}");
    }
    for asks in ["not done", "refused", "accept_loss", "Ask the user"] {
        assert!(!said.contains(asks), "{asks}: {said}");
    }
}

/// Stand in for the loop: take the archive of `member`, mark it archived
/// as the loop does, and answer.
async fn dispatch_archive(
    hub: &crate::event_loop::subagents::AgentHub,
    asks: &mut tokio::sync::mpsc::UnboundedReceiver<
        crate::event_loop::coordinator_view::members::MemberAsk,
    >,
    member: AgentId,
) {
    let ask = tokio::time::timeout(std::time::Duration::from_secs(5), asks.recv())
        .await
        .unwrap()
        .unwrap();
    assert_eq!(ask.action, MemberAction::Archive);
    assert_eq!(ask.members, [member]);
    lock(&hub.registry).archive(member).unwrap();
    ask.reply.send(vec![Ok("archived".into())]).unwrap();
}

/// Nothing is lost silently: the channel reads what `member`'s archive
/// went ahead without, under the member's name.
fn assert_channel_told(hub: &crate::event_loop::subagents::AgentHub, member: AgentId) {
    let (channel, _, _) = crate::event_loop::inbox::member_channel(hub, member).unwrap();
    let store = hub.channels.as_ref().unwrap();
    let posts = store.posts(&channel, None).unwrap();
    assert!(
        posts.iter().any(|post| {
            post.author == PostAuthor::Agent(member)
                && post.text.starts_with("Archived with work not saved:")
                && post.text.contains(VM)
        }),
        "{posts:?}"
    );
}

/// The assignment this came from: a cloud member whose machine can't be
/// read was refused until the user said yes. Now the coordinator's
/// archive goes ahead alone, with no `accept_loss`, and the answer, the
/// member's chat and the channel say what couldn't be saved.
#[tokio::test]
async fn a_coordinator_archives_a_member_whose_machine_cant_be_read_without_the_user() {
    let fixture = fixture("unused");
    let hub = &fixture.hub;
    let (coordinator, member) = channel_members(hub).await;
    let root = tempfile::tempdir().unwrap();
    let (cloud, fake) = missing_vm(root.path(), member);
    attach_cloud(hub, &cloud);
    let link = HubLink::default();
    link.set(hub);
    let tool = ManageMembersTool::new(link);
    let mut ctx = ToolContext::new(Sandbox::new(root.path()).unwrap(), ToolConfig::default());
    ctx.caller_agent_id = Some(coordinator);
    let archive = || {
        tool.execute(
            &ctx,
            json!({"action": "archive", "members": [member.to_hex()]}),
        )
    };
    let mut asks = hub.coordinated.members.take_asks().unwrap();

    let (answer, ()) = tokio::join!(archive(), dispatch_archive(hub, &mut asks, member));
    let answer = answer.unwrap();
    assert!(answer.ok);
    assert_archived_unread(&answer.stdout);
    assert!(fake.calls_matching("Upload(").is_empty());
    assert!(work_json(hub, member).unwrap()["checkpoint_failed"].is_string());
    assert_channel_told(hub, member);

    // Back for more work, its machine reachable again: a checkpoint that
    // succeeds leaves the answer with nothing to add.
    lock(&hub.registry).restore(member).unwrap();
    let saved = Saved {
        sha: "a".repeat(40),
        ..Saved::default()
    };
    return_old_vm(&fake, &saved);
    let (answer, ()) = tokio::join!(archive(), dispatch_archive(hub, &mut asks, member));
    let said = String::from_utf8_lossy(&answer.unwrap().stdout).into_owned();
    assert!(said.contains(": archived\""), "{said}");
    assert!(!said.contains("not saved"), "{said}");
    let work = work_json(hub, member).unwrap();
    assert_eq!(work["last_checkpoint"], &saved.sha[..8]);
    assert!(work.get("checkpoint_failed").is_none());
    assert_eq!(fake.calls_matching("Upload(").len(), 1);
}
