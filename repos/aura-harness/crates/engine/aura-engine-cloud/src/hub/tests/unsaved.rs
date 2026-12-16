//! What destroying a machine would lose, read from its shell
//! ([`CloudHub::unsaved_work`]).

use super::*;
use std::time::Duration;

const PROBE: Duration = Duration::from_secs(5);

fn answered(stdout: &str) -> crate::ExecOutput {
    crate::ExecOutput {
        exit_code: 0,
        stdout: stdout.as_bytes().to_vec(),
        stderr: Vec::new(),
    }
}

/// A placed agent whose machine's shell answers the probe with `out`.
async fn placed_answering(out: crate::ExecOutput) -> (Arc<CloudHub>, tempfile::TempDir, AgentId) {
    let (hub, fake, dir) = hub();
    fake.on_exec(Arc::new(move |_, command, _| {
        if command.contains("git status --porcelain") {
            out.clone()
        } else {
            crate::ExecOutput::default()
        }
    }));
    let agent = AgentId::generate();
    let project = dir.path().join("project");
    std::fs::create_dir_all(&project).expect("mkdir");
    adopt_machine_at(&hub, &fake, (agent, &project, None), "http://127.0.0.1:9").await;
    (hub, dir, agent)
}

#[tokio::test]
async fn a_clean_workspace_is_clean() {
    let (hub, _dir, agent) = placed_answering(answered("@@aura-unpushed@@\n")).await;
    let work = hub.unsaved_work(agent, PROBE).await.expect("placed");
    assert!(work.checked, "{:?}", work.unchecked_why);
    assert!(work.is_clean(), "{work:?}");
    assert_eq!(
        work.reachable, None,
        "shell access does not prove node contact"
    );
    assert_eq!(work.machine, "aura-sc01-0101");
    assert!(work.loss.contains("uncommitted work"), "{}", work.loss);
}

#[tokio::test]
async fn changed_files_and_unpushed_commits_are_listed() {
    let stdout = " M src/main.rs\n?? draft.md\n@@aura-unpushed@@\n1a2b3c4 half a fix\n";
    let (hub, _dir, agent) = placed_answering(answered(stdout)).await;
    let work = hub.unsaved_work(agent, PROBE).await.expect("placed");
    assert!(!work.is_clean());
    assert_eq!(work.uncommitted, [" M src/main.rs", "?? draft.md"]);
    assert_eq!(work.unpushed, ["1a2b3c4 half a fix"]);
}

#[tokio::test]
async fn a_shell_that_fails_is_not_checked_and_the_sleep_copy_is_named() {
    let failed = crate::ExecOutput {
        exit_code: 128,
        stdout: Vec::new(),
        stderr: b"fatal: not a git repository".to_vec(),
    };
    let (hub, _dir, agent) = placed_answering(failed).await;
    let dir = hub.home.join(agent.to_hex());
    std::fs::create_dir_all(&dir).expect("mkdir");
    let saved = serde_json::json!({
        "saved_ms": 1_700_000_000_000_u64,
        "patch": {"base_commit": "abc", "patch": "", "files": ["src/lib.rs"]},
    });
    std::fs::write(dir.join("at-sleep.json"), saved.to_string()).expect("write");

    let hex = agent.to_hex();
    hub.note_processes(&hex, Vec::new());
    let work = hub.unsaved_work(agent, PROBE).await.expect("placed");
    assert_eq!(
        work.reachable,
        Some(true),
        "the idle node reported over mesh"
    );
    hub.forget_processes(&hex);
    let disconnected = hub.unsaved_work(agent, PROBE).await.expect("placed");
    assert_eq!(disconnected.reachable, None);
    assert!(!work.checked);
    assert!(!work.is_clean(), "unread is never clean");
    let why = work.unchecked_why.unwrap_or_default();
    assert!(why.contains("not a git repository"), "{why}");
    assert_eq!(work.saved_at_sleep, ["src/lib.rs"]);
    assert_eq!(work.saved_at_ms, Some(1_700_000_000_000));
}

#[tokio::test]
async fn an_agent_not_placed_has_nothing_to_read() {
    let (hub, _fake, _dir) = hub();
    assert!(hub.unsaved_work(AgentId::generate(), PROBE).await.is_none());
}
