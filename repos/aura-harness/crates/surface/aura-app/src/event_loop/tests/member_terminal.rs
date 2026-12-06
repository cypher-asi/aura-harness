//! A command typed in a channel member's TERMINAL tab runs as a command
//! on the member's own machine, never as a message to it: a local
//! member's in its worktree, a cloud member's on its cloud machine. The
//! output ends in the terminal (`CommandFinished`, then `Complete`), and
//! nothing is shown in the chat or sent to the model.

use super::inbox::channel_with_member;
use super::*;
use crate::cloud::hub::test_support as hooks;
use crate::cloud::hub::PlacedAgent;
use crate::cloud::test_node::TestNode;
use crate::cloud::CloudHub;
use aura_engine_cloud::{ExecOutput, FakeProvider, MachineInfo, MachineStatus};
use aura_store_db::NewChannel;
use std::path::{Path, PathBuf};

/// The cloud member's machine.
const MACHINE: &str = "aura-eng7-7e1a";

/// How long the cloud machine may take to answer a command.
const STEP: Duration = Duration::from_secs(20);

/// The event the TERMINAL tab sends for `line` typed as `agent`'s.
fn typed(agent: AgentId, line: &str) -> UiEvent {
    UiEvent::RunCommand {
        agent_id: agent.to_hex(),
        command: line.to_string(),
        cols: 80,
    }
}

/// The commands among `sent` addressed to `agent`.
fn to_agent(sent: Vec<(Option<String>, UiCommand)>, agent: AgentId) -> Vec<UiCommand> {
    let hex = agent.to_hex();
    sent.into_iter()
        .filter(|(to, _)| to.as_deref() == Some(hex.as_str()))
        .map(|(_, command)| command)
        .collect()
}

/// What `agent`'s terminal printed and its exit code, from `sent`.
fn finished(sent: &[UiCommand]) -> Vec<(String, Option<i32>)> {
    sent.iter()
        .filter_map(|command| match command {
            UiCommand::CommandFinished { output, exit_code } => Some((output.clone(), *exit_code)),
            _ => None,
        })
        .collect()
}

/// Nothing in `sent` went to the chat as a message or started a turn.
fn assert_no_message(sent: &[UiCommand]) {
    let chat = sent.iter().find(|command| {
        matches!(
            command,
            UiCommand::ShowMessage(_) | UiCommand::TurnStarted { .. } | UiCommand::UserSteered(_)
        )
    });
    assert!(chat.is_none(), "a chat message was sent: {chat:?}");
}

fn git(dir: &Path, args: &[&str]) {
    let out = std::process::Command::new("git")
        .args(args)
        .current_dir(dir)
        .env("GIT_AUTHOR_NAME", "t")
        .env("GIT_AUTHOR_EMAIL", "t@t")
        .env("GIT_COMMITTER_NAME", "t")
        .env("GIT_COMMITTER_EMAIL", "t@t")
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "git {args:?}: {}",
        String::from_utf8_lossy(&out.stderr)
    );
}

/// A repo under `root` on `main`, one commit in.
fn repo(root: &Path) -> PathBuf {
    let repo = root.join("deck");
    std::fs::create_dir_all(&repo).unwrap();
    git(&repo, &["init", "-q", "-b", "main"]);
    std::fs::write(repo.join("README"), "deck\n").unwrap();
    git(&repo, &["add", "-A"]);
    git(&repo, &["commit", "-qm", "seed"]);
    repo
}

fn canonical(path: &Path) -> PathBuf {
    path.canonicalize()
        .unwrap_or_else(|err| panic!("{}: {err}", path.display()))
}

#[cfg(unix)]
#[tokio::test]
async fn a_local_members_terminal_runs_the_command_in_its_worktree() {
    if std::process::Command::new("git")
        .arg("--version")
        .output()
        .is_err()
    {
        return;
    }
    let (fixture, mut commands) = fixture();
    let root = TempDir::new().unwrap();
    let repo = repo(root.path());
    let (project_id, project) = support::open_project(&fixture.hub, &repo);
    let channel = NewChannel {
        slug: "deck".to_string(),
        title: "Deck".to_string(),
        project_id: Some(project_id),
        ..NewChannel::default()
    };
    let coordinator = channels::create_channel(&fixture.hub, channel)
        .await
        .unwrap()
        .coordinator;
    let member = channels::add_agent(&fixture.hub, coordinator, "reviewer")
        .unwrap()
        .agent_id();
    let worktree = subagents::lock(&fixture.hub.registry)
        .project_folder(member)
        .unwrap();
    assert_ne!(canonical(&worktree), canonical(&project), "its own folder");
    let mut b = borrowed(&fixture);
    let links = b.links.clone();
    let mut done = std::mem::replace(&mut b.done, mpsc::channel(1).1);
    let mut state = loop_state(&fixture, &mut b);
    drain(&mut commands);

    handle_ui_event(&mut state, typed(member, "pwd"), &links).await;
    let ran = next_done(&mut done).await;
    handle_work_done(&mut state, ran).await;

    let sent = to_agent(drain(&mut commands), member);
    assert_no_message(&sent);
    let finished = finished(&sent);
    assert_eq!(finished.len(), 1, "{sent:?}");
    let (output, exit_code) = &finished[0];
    assert_eq!(*exit_code, None, "{output}");
    assert_eq!(canonical(Path::new(output.trim())), canonical(&worktree));
    assert!(sent.iter().any(|c| matches!(c, UiCommand::Complete)));
    assert!(state.queued.len(member) == 0, "nothing waits as a message");
}

/// Fake boxd whose [`MACHINE`] runs `node`. Its shell prints `hi` for
/// `echo hi` and fails `false` with a line on stderr.
fn machine_running(node: &TestNode) -> FakeProvider {
    let fake = FakeProvider::new();
    let claims = node.exec_handler();
    fake.on_exec(Arc::new(move |machine, command, stdin| {
        let output = |exit_code, stdout: &[u8], stderr: &[u8]| ExecOutput {
            exit_code,
            stdout: stdout.to_vec(),
            stderr: stderr.to_vec(),
        };
        if command.ends_with("&& echo hi") {
            output(0, b"hi\n", b"")
        } else if command.ends_with("&& false") {
            output(1, b"", b"nope\n")
        } else {
            claims(machine, command, stdin)
        }
    }));
    fake.insert_machine(machine(&node.base));
    fake
}

/// The hub over `fake`, with `agent` placed on [`MACHINE`] and claimed.
async fn cloud_hub(agent: AgentId, dir: &Path, fake: &FakeProvider) -> Arc<CloudHub> {
    let store: Arc<dyn aura_store_db::Store> =
        Arc::new(RocksStore::open(dir.join("db"), false).unwrap());
    let hub = CloudHub::new(
        aura_config::CloudConfig::defaults(),
        store,
        dir.join("cloud"),
        Arc::new(fake.clone()),
        aura_engine_cloud::snapshots::AuraBinary::Installed,
    )
    .unwrap();
    let hex = agent.to_hex();
    hub.fleet()
        .adopt(&hex, "0://member", "p1", MACHINE, Vec::new(), None)
        .await
        .unwrap();
    hub.fleet().ensure_awake(&hex).await.expect("claimed");
    let project = dir.join("project");
    std::fs::create_dir_all(&project).unwrap();
    hooks::insert_placement(&hub, hex, placement(project));
    hub
}

/// [`MACHINE`], running at `base`, as boxd lists it.
fn machine(base: &str) -> MachineInfo {
    MachineInfo {
        id: "m-7".into(),
        name: MACHINE.into(),
        status: MachineStatus::Running,
        region: String::new(),
        vcpu: 2,
        memory_bytes: 4 << 30,
        disk_bytes: 20 << 30,
        domain: base.to_string(),
        public_ip: String::new(),
        ssh_port: 0,
        isolated: false,
        labels: std::collections::BTreeMap::new(),
        source: None,
        created_ms: 0,
        boot_ms: 0,
        last_connected_ms: 0,
    }
}

/// The member's placement on [`MACHINE`], its project at `project_dir`.
fn placement(project_dir: PathBuf) -> PlacedAgent {
    PlacedAgent {
        zns: "0://member".into(),
        name: "eng".into(),
        code: None,
        project: "p1".into(),
        project_dir,
        machine: MACHINE.into(),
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

/// The commands `agent` is sent until its terminal is let go
/// (`Complete`), the machine answering on a task of its own.
async fn until_complete(
    commands: &mut mpsc::Receiver<UiCommand>,
    agent: AgentId,
) -> Vec<UiCommand> {
    let hex = agent.to_hex();
    let mut sent = Vec::new();
    loop {
        let command = tokio::time::timeout(STEP, commands.recv())
            .await
            .expect("the command never finished")
            .expect("the commands channel closed");
        let UiCommand::ForAgent { agent_id, command } = command else {
            continue;
        };
        if agent_id != hex {
            continue;
        }
        let complete = matches!(*command, UiCommand::Complete);
        sent.push(*command);
        if complete {
            return sent;
        }
    }
}

#[tokio::test]
async fn a_cloud_members_terminal_runs_the_command_on_its_machine() {
    let (fixture, mut commands) = fixture();
    let _coordinator = channel_with_member(&fixture).await;
    let member = fixture.second;
    let node_dir = TempDir::new().unwrap();
    let node = TestNode::serve(node_dir.path(), "ok").await;
    let cloud_dir = TempDir::new().unwrap();
    let fake = machine_running(&node);
    let hub = cloud_hub(member, cloud_dir.path(), &fake).await;
    let mut b = borrowed(&fixture);
    let links = b.links.clone();
    let mut state = loop_state(&fixture, &mut b);
    state.cloud = cloud::CloudState::with_hub(hub);
    drain(&mut commands);

    handle_ui_event(&mut state, typed(member, "echo hi"), &links).await;
    let sent = until_complete(&mut commands, member).await;
    assert_no_message(&sent);
    assert_eq!(finished(&sent), [("hi\n".to_string(), None)]);
    let ran = format!("Exec({MACHINE}, cd \"$AURA_WORKSPACE\" && echo hi)");
    assert!(
        fake.calls().contains(&ran),
        "it ran on the member's machine"
    );
    assert!(!state.hub.is_running(member), "no local work started");

    // A failing command shows what it said and its exit code.
    handle_ui_event(&mut state, typed(member, "false"), &links).await;
    let sent = until_complete(&mut commands, member).await;
    assert_no_message(&sent);
    assert_eq!(finished(&sent), [("nope\n".to_string(), Some(1))]);
}
