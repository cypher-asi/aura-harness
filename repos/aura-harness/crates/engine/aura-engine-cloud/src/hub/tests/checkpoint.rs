//! Checkpoints of a cloud member taken and restored on its machine
//! ([`CloudHub::checkpoint_work`], [`CloudHub::restore_work`]).

use super::*;
use aura_exec_tools::git_tool::checkpoint::{FailKind, Report, Restore, RestoreState, Saved};
use std::time::Duration;

const LIMIT: Duration = Duration::from_secs(5);

/// A placed agent whose machine answers `aura node ...` with `stdout`,
/// and the commands it ran.
async fn placed_printing(
    stdout: String,
) -> (
    Arc<CloudHub>,
    tempfile::TempDir,
    AgentId,
    Arc<Mutex<Vec<String>>>,
) {
    let (hub, fake, dir) = hub();
    let ran = Arc::new(Mutex::new(Vec::new()));
    let seen = Arc::clone(&ran);
    fake.on_exec(Arc::new(move |_, command, _| {
        if command.contains("aura node") {
            seen.lock().push(command.to_string());
            crate::ExecOutput {
                exit_code: 0,
                stdout: stdout.as_bytes().to_vec(),
                stderr: Vec::new(),
            }
        } else {
            crate::ExecOutput::default()
        }
    }));
    let agent = AgentId::generate();
    let project = dir.path().join("project");
    std::fs::create_dir_all(&project).expect("mkdir");
    adopt_machine_at(&hub, &fake, (agent, &project, None), "http://127.0.0.1:9").await;
    (hub, dir, agent, ran)
}

#[tokio::test]
async fn a_checkpoint_runs_in_the_workspace_and_reads_its_report() {
    let saved = Saved {
        sha: "a".repeat(40),
        branch: "aura/x-ab12".into(),
        ..Saved::default()
    };
    let line = format!("progress\n{}\n", Report::Saved(saved.clone()).line());
    let (hub, _dir, agent, ran) = placed_printing(line).await;

    let got = hub
        .checkpoint_work(agent, 100, true, LIMIT)
        .await
        .expect("saved");

    assert_eq!(got, saved);
    let command = ran.lock().first().cloned().unwrap_or_default();
    assert!(command.starts_with("cd \"/workspace\" && "), "{command}");
    assert!(
        command.contains(&format!("node checkpoint --member {}", agent.to_hex())),
        "{command}"
    );
}

#[tokio::test]
async fn a_machine_whose_aura_cant_checkpoint_is_unconfirmed() {
    let (hub, _dir, agent, _) =
        placed_printing("error: unrecognized subcommand 'checkpoint'\n".into()).await;
    let failed = hub
        .checkpoint_work(agent, 100, true, LIMIT)
        .await
        .expect_err("unconfirmed");
    assert_eq!(failed.kind, FailKind::Other);
    assert!(
        failed.message.contains("can't checkpoint"),
        "{}",
        failed.message
    );
}

#[tokio::test]
async fn a_restore_reads_its_report_and_an_agent_not_placed_has_none() {
    let restore = Restore {
        sha: Some("b".repeat(40)),
        ..Restore::only(RestoreState::Restored, "restored")
    };
    let (hub, _dir, agent, ran) = placed_printing(Report::Restore(restore.clone()).line()).await;
    assert_eq!(hub.restore_work(agent, LIMIT).await, restore);
    assert!(
        ran.lock()[0].contains("node restore --member"),
        "{:?}",
        ran.lock()
    );

    let other = hub.restore_work(AgentId::generate(), LIMIT).await;
    assert_eq!(other.state, RestoreState::Failed);
    let failed = hub
        .checkpoint_work(AgentId::generate(), 100, true, LIMIT)
        .await;
    assert!(failed.is_err());
}

#[tokio::test]
async fn only_named_members_are_checkpointed_before_their_machine_sleeps() {
    let line = Report::Saved(Saved::default()).line();
    let (hub, _dir, agent, ran) = placed_printing(line).await;
    hub.checkpoint_before_sleep(agent).await;
    assert!(ran.lock().is_empty(), "not a member the app named");

    hub.set_checkpoint_members([agent].into_iter().collect());
    hub.checkpoint_before_sleep(agent).await;
    let reports = hub.take_sleep_checkpoints();
    assert_eq!(reports.len(), 1);
    assert!(reports[0].1.is_ok(), "{reports:?}");
    assert!(hub.take_sleep_checkpoints().is_empty(), "taken once");
}
