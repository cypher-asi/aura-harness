use super::*;

use crate::fleet::MachineEnd;
use crate::machine_env::WORKSPACE_DIR;
use crate::mesh::Holder;
use crate::{names, workspace, BootReporter, FakeProvider};

use aura_core_protocol::cloud::{MeshMail, MeshMailKind};
use aura_core_protocol::{ErrorMsg, OutboundMessage, TextDelta, ToolOutputMsg, ToolUseStart};
use aura_core_types::time::now_ms;
use aura_engine::{MessageKind, RemoteMail, RemoteRouter, ThreadId};

use aura_store_db::RocksStore;

pub(super) fn hub() -> (Arc<CloudHub>, FakeProvider, tempfile::TempDir) {
    hub_in(tempfile::tempdir().expect("tempdir"))
}

fn hub_in(dir: tempfile::TempDir) -> (Arc<CloudHub>, FakeProvider, tempfile::TempDir) {
    let store: Arc<dyn Store> =
        Arc::new(RocksStore::open(dir.path().join("db"), false).expect("open"));
    let fake = FakeProvider::new();
    let hub = CloudHub::new(
        CloudConfig::defaults(),
        store,
        dir.path().join("cloud"),
        Arc::new(fake.clone()),
        AuraBinary::Installed,
    )
    .expect("hub");
    (hub, fake, dir)
}

fn place_cloud(hub: &CloudHub, agent: AgentId, node: &str, owner: &Owner) {
    hub.directory.place(
        &agent.to_hex(),
        Holder {
            node: node.into(),
            url: Some(format!("https://{node}.boxd.sh")),
            project: "p1".into(),
            name: format!("agent on {node}"),
            owner: names::owner_tag(owner),
        },
    );
}

pub(super) fn test_git(dir: &Path, args: &[&str]) -> String {
    let out = std::process::Command::new("git")
        .arg("-C")
        .arg(dir)
        .args(args)
        .env("GIT_CONFIG_GLOBAL", "/dev/null")
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .output()
        .expect("git");
    assert!(
        out.status.success(),
        "git {args:?}: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    String::from_utf8_lossy(&out.stdout).trim().to_string()
}

pub(super) fn test_commit(dir: &Path, file: &str, message: &str) -> String {
    std::fs::write(dir.join(file), message).expect("write");
    test_git(dir, &["add", "-A"]);
    test_git(
        dir,
        &[
            "-c",
            "user.name=t",
            "-c",
            "user.email=t@t",
            "commit",
            "-q",
            "-m",
            message,
        ],
    );
    test_git(dir, &["rev-parse", "HEAD"])
}

/// A project with one commit and `origin`, if any.
pub(super) fn project_repo(dir: &Path, origin: Option<&str>) {
    std::fs::create_dir_all(dir).expect("mkdir");
    test_git(dir, &["init", "-q", "-b", "main"]);
    if let Some(url) = origin {
        test_git(dir, &["remote", "add", "origin", url]);
    }
    test_commit(dir, "a.txt", "first");
}

pub(super) fn request_in(project: &Path) -> PlaceRequest {
    PlaceRequest {
        agent: AgentId::new([1; 32]),
        agent_zns: "0://scout".into(),
        name: "scout".into(),
        code: Some("SC01".into()),
        project_id: "p1".into(),
        project_dir: project.to_path_buf(),
        build_command: None,
        fork_from: None,
        model: None,
        owner: Owner::Local,
        owner_name: None,
        clean: false,
    }
}

/// Answer the fake's execs by running them against `workspace`, with
/// `/tmp/` under `root`, and hand back the bundle they leave.
fn run_scripts_in(fake: &FakeProvider, root: &Path, workspace_dir: &Path) {
    let files = fake.clone();
    let root = root.to_path_buf();
    let workspace_dir = workspace_dir.to_path_buf();
    fake.on_exec(Arc::new(move |machine, command, _stdin| {
        let out = std::process::Command::new("sh")
            .arg("-c")
            .arg(command.replace("/tmp/", &format!("{}/", root.display())))
            .env("AURA_WORKSPACE", &workspace_dir)
            .env("GIT_CONFIG_GLOBAL", "/dev/null")
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .output()
            .expect("sh");
        if let Ok(bytes) = std::fs::read(root.join("aura-out.bundle")) {
            files.put_file(machine, workspace::OUT_BUNDLE, bytes);
        }
        crate::ExecOutput {
            exit_code: out.status.code().unwrap_or(-1),
            stdout: out.stdout,
            stderr: out.stderr,
        }
    }));
}

/// Place `agent` on a fake machine as a restart would find it.
async fn adopt_machine(
    hub: &CloudHub,
    fake: &FakeProvider,
    agent: AgentId,
    project: &Path,
    branch: Option<&str>,
) -> PlacedAgent {
    let domain = "aura-sc01-0101.boxd.sh";
    adopt_machine_at(hub, fake, (agent, project, branch), domain).await
}

/// The owner label a machine of the local profile is made with.
fn local_owner_label() -> std::collections::BTreeMap<String, String> {
    let tag = names::owner_tag(&Owner::Local);
    [(names::LABEL_OWNER.to_string(), tag)].into()
}

/// A running machine `name` of the local profile, its node at `domain`.
pub(super) fn local_machine(name: &str, domain: &str) -> crate::MachineInfo {
    crate::MachineInfo {
        id: "vm-1".into(),
        name: name.into(),
        status: crate::MachineStatus::Running,
        region: String::new(),
        vcpu: 4,
        memory_bytes: 0,
        disk_bytes: 0,
        domain: domain.to_string(),
        public_ip: String::new(),
        ssh_port: 0,
        isolated: true,
        shared: false,
        labels: local_owner_label(),
        source: None,
        created_ms: 0,
        boot_ms: 0,
        last_connected_ms: 0,
    }
}

/// [`adopt_machine`] on a machine whose node answers at `domain` (a
/// `http://` one for a node a test serves).
async fn adopt_machine_at(
    hub: &CloudHub,
    fake: &FakeProvider,
    (agent, project, branch): (AgentId, &Path, Option<&str>),
    domain: &str,
) -> PlacedAgent {
    adopt_machine_info(
        hub,
        fake,
        (agent, project, branch),
        local_machine("aura-sc01-0101", domain),
    )
    .await
}

pub(super) async fn adopt_machine_info(
    hub: &CloudHub,
    fake: &FakeProvider,
    (agent, project, branch): (AgentId, &Path, Option<&str>),
    machine: crate::MachineInfo,
) -> PlacedAgent {
    let name = machine.name.clone();
    fake.insert_machine(machine);
    hub.fleet
        .adopt(
            &agent.to_hex(),
            "0://scout",
            "p1",
            &name,
            ("", Vec::new()),
            None,
        )
        .await
        .expect("adopt");
    let placed = PlacedAgent {
        zns: "0://scout".into(),
        name: "scout".into(),
        code: None,
        project: "p1".into(),
        project_dir: project.to_path_buf(),
        machine: name,
        region: None,
        owner: None,
        owner_name: None,
        branch: branch.map(str::to_string),
        repo: None,
        fetched_tip: None,
        children: Vec::new(),
        turn: None,
        slept_ms: None,
    };
    hub.placements
        .lock()
        .agents
        .insert(agent.to_hex(), placed.clone());
    placed
}

fn alice() -> Owner {
    Owner::Zid {
        user_id: "alice".into(),
    }
}

fn bob() -> Owner {
    Owner::Zid {
        user_id: "bob".into(),
    }
}

fn mail_to(from: AgentId, from_node: &str, to: AgentId, id: u64) -> MeshMail {
    MeshMail {
        attachments: None,
        id,
        from_node: from_node.into(),
        thread: format!("{from_node}:t1"),
        subject: "s".into(),
        from: from.to_hex(),
        from_name: "scout".into(),
        to: to.to_hex(),
        kind: MeshMailKind::Request,
        text: "hi".into(),
        sent_ms: 0,
    }
}

fn ack_error(frame: MeshFrame) -> Option<String> {
    let MeshFrame::MailAck {
        delivered, error, ..
    } = frame
    else {
        panic!("not an ack");
    };
    (!delivered).then(|| error.unwrap_or_default())
}

mod accrued;
mod after_update;
mod boundaries;
mod build_provider;
mod checkpoint;
mod cloud_binary;
mod disk_full;
mod domain_moved;
mod forged_mail;
mod github;
mod integration_calls;
mod kept;
#[cfg(unix)]
mod kept_origin;
mod local_fallback;
pub(super) mod mail;
mod mail_acks;
mod managed_checkpoint;
mod managed_reconnect;
mod node_log;
mod plan_routes;
mod previews;
mod queue_runner;
mod rebuilt_build;
mod recall_unreachable;
mod reconnect_stages;
mod reconnects;
pub(super) use reconnects::answer_claims;
mod recover_busy;
mod reopen;
mod restart_adoption;
mod runner_rollback;
mod seeding;
mod ship_home;
mod spawns;
mod spawns_done;
mod startup_outage;
mod task_branches;
mod tools_note;
mod turn_input;
mod turn_message;
mod unsaved;
mod update_outcome;
mod update_stages;
mod updates;
mod uploads;
mod wire;
