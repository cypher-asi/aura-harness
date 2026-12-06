//! The user's terminal: their shell in the terminal's folder, `cd`
//! carried over, and none of the agents' command policy.

use super::super::shell_env::ShellEnv;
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
    run_with(dir, None, line)
}

/// Run `line` in `dir`, its shell starting with `env`.
#[cfg(unix)]
fn run_with(dir: &Path, env: Option<ShellEnv>, line: &str) -> UserCommandRun {
    run_user_command(&UserCommand {
        line: line.to_string(),
        cwd: dir.to_path_buf(),
        env,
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
    assert_eq!((ran.exit_code, ran.cwd, ran.env), (4, None, None));
}

#[cfg(unix)]
#[test]
fn exported_variables_carry_over_to_the_next_line() {
    let dir = TempDir::new().unwrap();
    let first = run_in(dir.path(), "export AURA_T_X=1; AURA_T_LOCAL=2");
    let env = first.env.expect("the variables are reported");
    assert_eq!(env.get("AURA_T_X"), Some(std::ffi::OsStr::new("1")));
    assert_eq!(env.get("AURA_T_LOCAL"), None, "not exported");

    let second = run_with(dir.path(), Some(env), "printf '%s\\n' \"$AURA_T_X\"");
    assert_eq!(second.output, "1\n", "{second:?}");
    let kept = second.env.expect("still reported");
    assert_eq!(kept.get("AURA_T_X"), Some(std::ffi::OsStr::new("1")));
}

#[cfg(unix)]
#[test]
fn an_unset_variable_stays_unset_on_the_next_line() {
    let dir = TempDir::new().unwrap();
    let set = run_in(dir.path(), "export AURA_T_GONE=here").env;
    let unset = run_with(dir.path(), set, "unset AURA_T_GONE").env;
    assert!(unset.is_some());
    let ran = run_with(
        dir.path(),
        unset,
        "printf '[%s]\\n' \"${AURA_T_GONE-unset}\"",
    );
    assert_eq!(ran.output, "[unset]\n");
}

/// `cd -` needs the folder the terminal was in before, which the shell
/// keeps in `OLDPWD`.
#[cfg(unix)]
#[test]
fn cd_dash_goes_back_to_the_folder_before() {
    let dir = TempDir::new().unwrap();
    std::fs::create_dir(dir.path().join("sub")).unwrap();
    let first = run_in(dir.path(), "cd sub");
    let sub = first.cwd.expect("the folder is reported");

    let back = run_with(&sub, first.env, "cd - >/dev/null");

    assert_eq!(back.exit_code, 0, "{back:?}");
    assert_eq!(
        back.cwd.unwrap().canonicalize().unwrap(),
        dir.path().canonicalize().unwrap()
    );
}

#[cfg(unix)]
#[test]
fn the_state_files_are_removed_after_the_line() {
    let dir = TempDir::new().unwrap();
    let ran = run_in(
        dir.path(),
        "printf '%s %s' \"$AURA_TERMINAL_CWD_FILE\" \"$AURA_TERMINAL_ENV_FILE\"",
    );
    let files: Vec<&str> = ran.output.split(' ').collect();
    assert_eq!(files.len(), 2, "{ran:?}");
    for file in files {
        assert!(!Path::new(file).exists(), "{file} is left behind");
    }
}

#[test]
fn a_folder_that_is_gone_is_an_error() {
    let dir = TempDir::new().unwrap();
    let gone = dir.path().join("gone");
    let result = run_user_command(&UserCommand {
        line: "pwd".to_string(),
        cwd: gone,
        env: None,
        cols: 80,
        timeout: Duration::from_secs(10),
        owner: "user-terminal-test".to_string(),
        output: LiveOutput::default(),
    });
    assert!(matches!(result, Err(ToolError::CommandFailed(_))));
}
