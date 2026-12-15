//! A cloud agent's terminal, its machine played by `sh` on this one: the
//! folder and exported variables carry over between lines, the folder
//! survives a restart and the variables don't, and a move between this
//! computer and the machine opens the terminal in its new home.

use super::*;
use aura_engine_cloud::ExecOutput;
use std::io::Write;
use tempfile::TempDir;

/// Run `command` as a machine's exec runs it, with `workspace` as its
/// project folder (`$AURA_WORKSPACE`): `sh -c`, in that folder, with
/// `stdin`.
pub(crate) fn run_as_machine(workspace: &Path, command: &str, stdin: &[u8]) -> ExecOutput {
    let mut child = std::process::Command::new("sh")
        .arg("-c")
        .arg(format!("cd \"$AURA_WORKSPACE\" && {command}"))
        .env("AURA_WORKSPACE", workspace)
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .spawn()
        .expect("sh starts");
    if let Some(mut input) = child.stdin.take() {
        input.write_all(stdin).expect("the script is written");
    }
    let out = child.wait_with_output().expect("sh ends");
    ExecOutput {
        exit_code: out.status.code().unwrap_or(-1),
        stdout: out.stdout,
        stderr: out.stderr,
    }
}

/// What `line` prints in `agent`'s cloud terminal of `terminals`, its
/// machine's project folder `home`.
async fn printed(terminals: &Terminals, agent: AgentId, home: &Path, line: &str) -> String {
    let workspace = home.to_path_buf();
    let ran = terminals
        .run_on_machine(agent, home, line, |command, stdin| async move {
            Ok(run_as_machine(&workspace, &command, &stdin))
        })
        .await
        .unwrap();
    assert_eq!(ran.run.exit_code, 0, "{line}: {ran:?}");
    ran.run.output.trim().to_string()
}

const SHOW: &str = "basename \"$PWD\"; echo \"[${AURA_T_FOO-unset}]\"";

#[tokio::test]
async fn cd_and_exported_variables_carry_over_on_the_machine() {
    let home = TempDir::new().unwrap();
    std::fs::create_dir(home.path().join("sub")).unwrap();
    let terminals = Terminals::default();
    let (agent, other) = (AgentId::generate(), AgentId::generate());

    printed(
        &terminals,
        agent,
        home.path(),
        "cd sub && export AURA_T_FOO=bar",
    )
    .await;
    assert_eq!(
        printed(&terminals, agent, home.path(), SHOW).await,
        "sub\n[bar]"
    );
    assert_eq!(
        terminals.cloud_dir(agent, home.path()).await,
        home.path().join("sub")
    );
    let name = home.path().file_name().unwrap().to_str().unwrap();
    assert_eq!(
        printed(&terminals, other, home.path(), SHOW).await,
        format!("{name}\n[unset]"),
        "another agent's terminal"
    );
}

#[tokio::test]
async fn a_line_that_did_not_reach_the_machine_leaves_the_terminal_as_it_was() {
    let home = TempDir::new().unwrap();
    std::fs::create_dir(home.path().join("sub")).unwrap();
    let terminals = Terminals::default();
    let agent = AgentId::generate();
    printed(&terminals, agent, home.path(), "cd sub").await;

    let failed = terminals
        .run_on_machine(agent, home.path(), "cd ..", |_, _| async {
            Err("the machine is asleep".to_string())
        })
        .await;

    assert_eq!(failed, Err("the machine is asleep".to_string()));
    assert_eq!(
        terminals.cloud_dir(agent, home.path()).await,
        home.path().join("sub")
    );
}

/// After a restart the cloud terminal is in the folder it was in; what
/// it exported is gone, and nothing of it was written.
#[tokio::test]
async fn the_machines_folder_survives_a_restart_and_the_variables_do_not() {
    let (data, home) = (TempDir::new().unwrap(), TempDir::new().unwrap());
    std::fs::create_dir(home.path().join("sub")).unwrap();
    let agent = AgentId::generate();
    let before = Terminals::kept_under(data.path());
    printed(
        &before,
        agent,
        home.path(),
        "cd sub; export AURA_T_FOO=s3cret",
    )
    .await;
    drop(before);

    let kept = data
        .path()
        .join("sessions")
        .join(agent.to_hex())
        .join("terminal.json");
    let written = std::fs::read_to_string(kept).unwrap();
    assert!(!written.contains("s3cret"), "{written}");
    assert!(written.contains("\"cloud\""), "{written}");

    let after = Terminals::kept_under(data.path());
    assert_eq!(
        after.cloud_dir(agent, home.path()).await,
        home.path().join("sub")
    );
    assert_eq!(
        printed(&after, agent, home.path(), SHOW).await,
        "sub\n[unset]"
    );
}

/// A terminal kept on one computer opens in its home on the other: the
/// folder and variables of the machine never reach this one.
#[tokio::test]
async fn moving_between_here_and_the_machine_opens_the_new_home() {
    let (data, home) = (TempDir::new().unwrap(), TempDir::new().unwrap());
    std::fs::create_dir(home.path().join("sub")).unwrap();
    let agent = AgentId::generate();
    let terminals = Terminals::kept_under(data.path());
    printed(
        &terminals,
        agent,
        home.path(),
        "cd sub; export AURA_T_FOO=bar",
    )
    .await;

    assert_eq!(terminals.dir(agent, home.path()).await, home.path(), "here");
    let ran = terminals
        .run(agent, home.path(), SHOW, 80, LiveOutput::default())
        .await
        .unwrap();
    assert!(ran.run.output.contains("[unset]"), "{ran:?}");

    drop(terminals);
    let restarted = Terminals::kept_under(data.path());
    assert_eq!(
        restarted.dir(agent, home.path()).await,
        home.path(),
        "the machine's folder is not this computer's"
    );
}

/// A terminal kept before cloud terminals were is this computer's.
#[tokio::test]
async fn a_terminal_kept_without_a_machine_is_this_computers() {
    let (data, home) = (TempDir::new().unwrap(), TempDir::new().unwrap());
    let sub = home.path().join("sub");
    std::fs::create_dir(&sub).unwrap();
    let agent = AgentId::generate();
    let file = data
        .path()
        .join("sessions")
        .join(agent.to_hex())
        .join("terminal.json");
    std::fs::create_dir_all(file.parent().unwrap()).unwrap();
    let old = serde_json::json!({ "home": home.path(), "cwd": sub });
    std::fs::write(&file, old.to_string()).unwrap();

    let terminals = Terminals::kept_under(data.path());
    assert_eq!(terminals.dir(agent, home.path()).await, sub);
}
