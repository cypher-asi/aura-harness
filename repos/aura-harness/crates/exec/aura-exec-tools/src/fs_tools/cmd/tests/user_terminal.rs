//! The user's terminal: their shell in the terminal's folder, `cd`
//! carried over, and none of the agents' command policy.

use super::super::user_terminal::{pick_shell, run_user_command, UserCommand, UserCommandRun};
use super::*;
use std::path::PathBuf;
use std::time::Duration;

#[test]
fn the_users_posix_shell_runs_lines_and_any_other_falls_back_to_sh() {
    let cases = [
        (Some("/bin/bash"), "/bin/bash"),
        (Some("/usr/bin/zsh"), "/usr/bin/zsh"),
        (Some("/bin/dash"), "/bin/dash"),
        (Some("/usr/bin/fish"), "sh"),
        (Some("/usr/bin/nu"), "sh"),
        (Some(""), "sh"),
        (None, "sh"),
    ];
    for (shell, picked) in cases {
        assert_eq!(pick_shell(shell), picked, "{shell:?}");
    }
}

#[cfg(unix)]
fn run_in(dir: &Path, line: &str) -> UserCommandRun {
    run_user_command(&UserCommand {
        line: line.to_string(),
        cwd: dir.to_path_buf(),
        cols: 80,
        timeout: Duration::from_secs(10),
        owner: "user-terminal-test".to_string(),
        output: LiveOutput::default(),
    })
    .expect("the line ran")
}

#[cfg(unix)]
#[test]
fn cd_reports_the_folder_the_shell_ended_in() {
    let dir = TempDir::new().unwrap();
    std::fs::create_dir(dir.path().join("sub")).unwrap();

    let ran = run_in(dir.path(), "cd sub");

    assert_eq!(ran.exit_code, 0, "{ran:?}");
    let cwd = ran.cwd.expect("the folder is reported");
    assert_eq!(
        cwd.canonicalize().unwrap(),
        dir.path().join("sub").canonicalize().unwrap()
    );
}

#[cfg(unix)]
#[test]
fn a_line_runs_in_the_given_folder() {
    let dir = TempDir::new().unwrap();
    let ran = run_in(dir.path(), "pwd");
    let printed = PathBuf::from(ran.output.trim());
    assert_eq!(
        printed.canonicalize().unwrap(),
        dir.path().canonicalize().unwrap()
    );
}

/// `cd ..` is what the agents' allowlist refused; a program it doesn't
/// list runs too.
#[cfg(unix)]
#[test]
fn builtins_and_unlisted_programs_run() {
    let dir = TempDir::new().unwrap();
    let ran = run_in(dir.path(), "cd .. && export X=1 && printf '%s\\n' \"$X\"");
    assert_eq!((ran.exit_code, ran.output.as_str()), (0, "1\n"), "{ran:?}");
}

#[cfg(unix)]
#[test]
fn a_failure_keeps_its_output_and_exit_code() {
    let dir = TempDir::new().unwrap();
    let ran = run_in(dir.path(), "echo nope; false");
    assert_eq!(ran.exit_code, 1);
    assert_eq!(ran.output, "nope\n");
    assert!(!ran.stopped);
    assert!(ran.cwd.is_some(), "the folder is still reported");
}

#[cfg(unix)]
#[test]
fn a_line_that_exits_the_shell_reports_no_folder() {
    let dir = TempDir::new().unwrap();
    let ran = run_in(dir.path(), "exit 4");
    assert_eq!((ran.exit_code, ran.cwd), (4, None));
}

#[test]
fn a_folder_that_is_gone_is_an_error() {
    let dir = TempDir::new().unwrap();
    let gone = dir.path().join("gone");
    let result = run_user_command(&UserCommand {
        line: "pwd".to_string(),
        cwd: gone,
        cols: 80,
        timeout: Duration::from_secs(10),
        owner: "user-terminal-test".to_string(),
        output: LiveOutput::default(),
    });
    assert!(matches!(result, Err(ToolError::CommandFailed(_))));
}
