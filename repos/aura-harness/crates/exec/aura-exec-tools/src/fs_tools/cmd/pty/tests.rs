use super::*;

#[test]
fn normalizes_line_endings_and_redraws() {
    assert_eq!(normalize_terminal_output("a\r\nb\r\n"), "a\nb\n");
    assert_eq!(
        normalize_terminal_output("10%\r50%\r100%\r\ndone"),
        "100%\ndone"
    );
    assert_eq!(normalize_terminal_output("x\r\r\n"), "x\n");
}

#[cfg(unix)]
fn run(sandbox: &Sandbox, command: &PtyCommand<'_>, cols: u16) -> ToolResult {
    cmd_run_in_pty(
        sandbox,
        command,
        None,
        cols,
        10_000,
        &crate::ProcessTags::default(),
    )
    .expect("pseudo-terminal available")
    .expect("command ran")
}

#[cfg(unix)]
#[test]
fn output_goes_to_a_terminal() {
    let dir = tempfile::tempdir().unwrap();
    let sandbox = Sandbox::new(dir.path()).unwrap();
    let result = run(
        &sandbox,
        &PtyCommand::ShellScript("test -t 1 && echo tty; echo err >&2"),
        80,
    );
    assert!(result.ok);
    assert_eq!(String::from_utf8_lossy(&result.stdout), "tty\nerr\n");
}

#[cfg(unix)]
#[test]
fn ls_lays_out_columns_to_the_terminal_width() {
    let dir = tempfile::tempdir().unwrap();
    for name in ["alpha", "bravo", "charlie", "delta"] {
        std::fs::write(dir.path().join(name), "").unwrap();
    }
    let sandbox = Sandbox::new(dir.path()).unwrap();
    let args = Vec::new();
    let result = run(
        &sandbox,
        &PtyCommand::Program {
            program: "ls",
            args: &args,
        },
        80,
    );
    let stdout = String::from_utf8_lossy(&result.stdout);
    let first_line = stdout.lines().next().unwrap_or_default();
    assert!(
        first_line.contains("alpha") && first_line.contains("delta"),
        "{stdout:?}"
    );
}

#[cfg(unix)]
#[test]
fn stdin_is_closed() {
    let dir = tempfile::tempdir().unwrap();
    let sandbox = Sandbox::new(dir.path()).unwrap();
    let start = Instant::now();
    let result = run(&sandbox, &PtyCommand::ShellScript("cat; echo done"), 80);
    assert!(start.elapsed() < Duration::from_secs(5));
    assert_eq!(String::from_utf8_lossy(&result.stdout).trim(), "done");
}

#[cfg(unix)]
#[test]
fn failure_keeps_output_and_exit_code() {
    let dir = tempfile::tempdir().unwrap();
    let sandbox = Sandbox::new(dir.path()).unwrap();
    let result = run(&sandbox, &PtyCommand::ShellScript("echo nope; exit 3"), 80);
    assert!(!result.ok);
    assert_eq!(result.exit_code, Some(3));
    assert_eq!(String::from_utf8_lossy(&result.stdout), "nope\n");
}

#[cfg(unix)]
#[test]
fn timeout_kills_the_command() {
    let dir = tempfile::tempdir().unwrap();
    let sandbox = Sandbox::new(dir.path()).unwrap();
    let start = Instant::now();
    let result = cmd_run_in_pty(
        &sandbox,
        &PtyCommand::ShellScript("sleep 30"),
        None,
        80,
        200,
        &crate::ProcessTags::default(),
    )
    .expect("pseudo-terminal available");
    assert!(matches!(result, Err(ToolError::CommandFailed(_))));
    assert!(start.elapsed() < Duration::from_secs(5));
}
