//! A coordinator retries an archive after the provider couldn't find the VM.

use crate::event_loop::channels::{add_agent, create_channel};
use crate::event_loop::checkpoints::{attach_cloud, work_json};
use crate::event_loop::coordinator_view::members::{ManageMembersTool, MemberAction};
use crate::event_loop::subagents::tests::fixture;
use crate::event_loop::HubLink;
use aura_core_types::AgentId;
use aura_engine_cloud::hub::{test_support, CloudHub};
use aura_engine_cloud::snapshots::AuraBinary;
use aura_engine_cloud::{ExecOutput, FakeProvider, MachineInfo, MachineStatus};
use aura_exec_tools::git_tool::checkpoint::{Report, Saved};
use aura_exec_tools::{Sandbox, Tool, ToolConfig, ToolContext};
use aura_store_db::{NewChannel, RocksStore};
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

fn assert_missing(stdout: &[u8]) {
    let said = String::from_utf8_lossy(stdout);
    for why in [
        "archive was refused",
        VM,
        "not found",
        "couldn't be read",
        "accept_loss",
    ] {
        assert!(said.contains(why), "{said}");
    }
}

#[tokio::test]
async fn coordinator_archive_rechecks_a_failed_checkpoint_before_dispatch() {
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

    let answer = archive().await.unwrap();
    assert_missing(&answer.stdout);
    assert!(asks.try_recv().is_err());
    assert!(fake.calls_matching("Upload(").is_empty());
    assert!(work_json(hub, member).unwrap()["checkpoint_failed"].is_string());

    let saved = Saved {
        sha: "a".repeat(40),
        ..Saved::default()
    };
    return_old_vm(&fake, &saved);
    let dispatch = async {
        let ask = tokio::time::timeout(std::time::Duration::from_secs(5), asks.recv())
            .await
            .unwrap()
            .unwrap();
        assert_eq!(ask.action, MemberAction::Archive);
        assert_eq!(ask.members, [member]);
        let work = work_json(hub, member).unwrap();
        assert_eq!(work["last_checkpoint"], &saved.sha[..8]);
        assert!(work.get("checkpoint_failed").is_none());
        ask.reply.send(vec![Ok("archived".into())]).unwrap();
    };
    let (answer, ()) = tokio::join!(archive(), dispatch);
    assert!(String::from_utf8_lossy(&answer.unwrap().stdout).contains("archived"));
    assert_eq!(fake.calls_matching("Upload(").len(), 1);
}
