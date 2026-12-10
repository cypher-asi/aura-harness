//! The node's secrets never reach a command it starts: over pipes, as a
//! shell script, in a terminal, or as a line in the user's terminal.

use super::super::user_terminal::{run_user_command, UserCommand};
use super::*;
use std::time::Duration;

/// Fake secrets, as the node's environment holds them. None is real.
const NODE_ENV: [(&str, &str); 3] = [
    ("AURA_NODE_AUTH_TOKEN", "not-a-real-node-token"),
    ("ANTHROPIC_API_KEY", "not-a-real-model-key"),
    ("AURA_GATEWAY_JWT", "not-a-real-jwt"),
];

#[test]
fn a_command_the_node_starts_sees_none_of_its_secrets() {
    // This test binary again, as the node that runs the commands.
    let inner = format!(
        "{}::with_secrets_in_the_env_commands_see_none",
        module_path!().split_once("::").unwrap().1
    );
    let output = std::process::Command::new(std::env::current_exe().unwrap())
        .args(["--exact", &inner, "--ignored", "--nocapture"])
        .envs(NODE_ENV)
        .output()
        .unwrap();
    let stdout = String::from_utf8_lossy(&output.stdout);
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(output.status.success(), "{stdout}\n{stderr}");
    assert!(stdout.contains("1 passed"), "the inner test ran: {stdout}");
}

#[test]
#[ignore = "run by a_command_the_node_starts_sees_none_of_its_secrets"]
fn with_secrets_in_the_env_commands_see_none() {
    if NODE_ENV
        .iter()
        .any(|(name, _)| std::env::var_os(name).is_none())
    {
        return;
    }
    let (sandbox, dir) = create_test_sandbox();
    let piped = cmd_run(&sandbox, "env", &[], None, 5_000).unwrap();
    assert_sees_no_secret("over pipes", &piped.stdout);
    let script = cmd_run_shell_script(&sandbox, "env", None, 5_000, &ProcessTags::default());
    assert_sees_no_secret("as a script", &script.unwrap().stdout);
    let pty_script = super::pty::PtyCommand::ShellScript("env");
    if let Some(in_pty) = super::pty::cmd_run_in_pty(
        &sandbox,
        &pty_script,
        None,
        80,
        5_000,
        &ProcessTags::default(),
    ) {
        assert_sees_no_secret("in a terminal", &in_pty.unwrap().stdout);
    }
    let users = run_user_command(&UserCommand {
        line: "env".to_string(),
        cwd: dir.path().to_path_buf(),
        env: None,
        cols: 80,
        timeout: Duration::from_secs(10),
        owner: "node-secrets-test".to_string(),
        output: LiveOutput::default(),
    })
    .unwrap();
    assert_sees_no_secret("in the user's terminal", users.output.as_bytes());
}

/// `stdout`, the output of `env`, shows `PATH` but none of [`NODE_ENV`].
/// Failures name the variable, never its value.
fn assert_sees_no_secret(how: &str, stdout: &[u8]) {
    let seen = String::from_utf8_lossy(stdout);
    assert!(seen.contains("PATH="), "{how}: the env was read");
    for (name, value) in NODE_ENV {
        assert!(!seen.contains(name), "{how}: {name} reached the command");
        assert!(!seen.contains(value), "{how}: {name}'s value reached it");
    }
}
