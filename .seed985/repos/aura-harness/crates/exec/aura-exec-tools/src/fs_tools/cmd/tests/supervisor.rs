use super::*;

/// The desktop supervisor's variables, as it starts the app with them.
const SUPERVISOR_ENV: [(&str, &str); 3] = [
    ("AURA_SUPERVISED", "1"),
    ("AURA_SUPERVISOR_PID", "4242"),
    ("AURA_SUPERVISOR_RUN_DIR", "/tmp/aura-supervisor"),
];

#[test]
fn an_agents_command_started_by_a_supervised_app_does_not_see_the_supervisor() {
    // This test binary again, as the supervised app that runs the commands.
    let inner = format!(
        "{}::under_a_supervisor_commands_see_none_of_its_variables",
        module_path!().split_once("::").unwrap().1
    );
    let output = std::process::Command::new(std::env::current_exe().unwrap())
        .args(["--exact", &inner, "--ignored", "--nocapture"])
        .envs(SUPERVISOR_ENV)
        .output()
        .unwrap();
    let stdout = String::from_utf8_lossy(&output.stdout);
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(output.status.success(), "{stdout}\n{stderr}");
    assert!(stdout.contains("1 passed"), "the inner test ran: {stdout}");
}

#[test]
#[ignore = "run by an_agents_command_started_by_a_supervised_app_does_not_see_the_supervisor"]
fn under_a_supervisor_commands_see_none_of_its_variables() {
    if SUPERVISOR_ENV
        .iter()
        .any(|(name, _)| std::env::var_os(name).is_none())
    {
        return;
    }
    let (sandbox, _dir) = create_test_sandbox();
    let piped = cmd_run(&sandbox, "env", &[], None, 5_000).unwrap();
    assert_sees_no_supervisor("over pipes", &piped);
    let script = super::pty::PtyCommand::ShellScript("env");
    if let Some(in_pty) =
        super::pty::cmd_run_in_pty(&sandbox, &script, None, 80, 5_000, &ProcessTags::default())
    {
        assert_sees_no_supervisor("in a terminal", &in_pty.unwrap());
    }
}

fn assert_sees_no_supervisor(how: &str, result: &ToolResult) {
    let seen = String::from_utf8_lossy(&result.stdout);
    assert!(result.ok, "{how}: {seen}");
    assert!(seen.contains("PATH="), "{how}, the environment: {seen}");
    for (name, _) in SUPERVISOR_ENV {
        assert!(!seen.contains(name), "{how}, {name} reached it: {seen}");
    }
}
