//! A terminal on another machine: each line is a fresh command there,
//! and the folder and exported variables carry over through
//! [`MachineLine`], run here by `sh` as a machine's exec would run it.

use super::super::machine_terminal::MachineLine;
use super::super::shell_env::ShellEnv;
use super::super::user_terminal::UserCommandRun;
use super::*;
use std::ffi::OsStr;
use std::io::Write;
use std::path::PathBuf;

/// The terminal's session between lines, as its caller keeps it.
#[derive(Default)]
struct Session {
    cwd: Option<PathBuf>,
    env: Option<ShellEnv>,
}

impl Session {
    /// Run `line` in `workspace` as a machine's exec does: `sh -c` with
    /// the script on stdin, after `cd "$AURA_WORKSPACE"`. Keeps what it
    /// ended in, when it said.
    fn run(&mut self, workspace: &Path, line: &str) -> UserCommandRun {
        let machine = MachineLine::new(line, self.cwd.as_deref(), self.env.as_ref());
        assert!(!machine.command().contains("hunter2"), "values stay off it");
        let mut child = std::process::Command::new("sh")
            .arg("-c")
            .arg(format!("cd \"$AURA_WORKSPACE\" && {}", machine.command()))
            .env("AURA_WORKSPACE", workspace)
            .env("AURA_T_MACHINE", "set by the machine")
            .stdin(std::process::Stdio::piped())
            .stdout(std::process::Stdio::piped())
            .stderr(std::process::Stdio::piped())
            .spawn()
            .unwrap();
        child
            .stdin
            .take()
            .unwrap()
            .write_all(&machine.stdin())
            .unwrap();
        let out = child.wait_with_output().unwrap();
        let stderr = String::from_utf8_lossy(&out.stderr).trim().to_string();
        let mut ran = machine.finish(out.status.code().unwrap_or(-1), &out.stdout, &stderr);
        if let Some(cwd) = &ran.cwd {
            self.cwd = Some(cwd.clone());
        }
        if let Some(env) = ran.env.take() {
            self.env = Some(env);
        }
        ran
    }

    /// What `line` printed, which must succeed.
    fn printed(&mut self, workspace: &Path, line: &str) -> String {
        let ran = self.run(workspace, line);
        assert_eq!(ran.exit_code, 0, "{line}: {ran:?}");
        ran.output.trim_end().to_string()
    }
}

#[test]
fn cd_export_unset_and_cd_back_carry_over_between_lines() {
    let workspace = TempDir::new().unwrap();
    std::fs::create_dir(workspace.path().join("sub")).unwrap();
    let mut session = Session::default();
    let show = "basename \"$PWD\"; echo \"[${AURA_T_FOO-unset}]\"";

    session.printed(workspace.path(), "cd sub && export AURA_T_FOO=bar");
    assert_eq!(session.printed(workspace.path(), show), "sub\n[bar]");

    session.printed(workspace.path(), "unset AURA_T_FOO; cd - >/dev/null");
    let home = workspace.path().file_name().unwrap().to_str().unwrap();
    assert_eq!(
        session.printed(workspace.path(), show),
        format!("{home}\n[unset]")
    );
}

#[test]
fn values_with_quotes_and_newlines_come_back_whole_and_stay_off_the_command() {
    let workspace = TempDir::new().unwrap();
    let mut session = Session::default();
    session.printed(
        workspace.path(),
        "export AURA_T_TOKEN=hunter2 AURA_T_ODD=\"it's\n\\\"two\\\" lines\"",
    );
    let env = session.env.as_ref().expect("the variables came back");
    assert_eq!(
        env.get("AURA_T_ODD"),
        Some(OsStr::new("it's\n\"two\" lines"))
    );

    assert_eq!(
        session.printed(
            workspace.path(),
            "printf '%s|%s' \"$AURA_T_ODD\" \"$AURA_T_TOKEN\""
        ),
        "it's\n\"two\" lines|hunter2"
    );
}

/// A kept session is exactly what the shell had: a variable the machine
/// sets anew for each command is gone once the user unset it.
#[test]
fn a_kept_session_starts_with_its_variables_alone() {
    let workspace = TempDir::new().unwrap();
    let mut session = Session::default();
    let show = "echo \"[${AURA_T_MACHINE-unset}]\"";
    assert_eq!(
        session.printed(workspace.path(), show),
        "[set by the machine]"
    );
    session.printed(workspace.path(), "unset AURA_T_MACHINE");
    assert_eq!(session.printed(workspace.path(), show), "[unset]");
}

#[test]
fn exit_reports_no_folder_and_no_variables() {
    let workspace = TempDir::new().unwrap();
    std::fs::create_dir(workspace.path().join("sub")).unwrap();
    let mut session = Session::default();
    session.printed(workspace.path(), "cd sub; export AURA_T_FOO=bar");

    let exited = session.run(workspace.path(), "echo bye; cd ..; exit 3");

    assert_eq!(exited.exit_code, 3);
    assert_eq!(exited.output, "bye\n");
    assert_eq!((exited.cwd, exited.env), (None, None));
    assert_eq!(
        session.printed(workspace.path(), "basename \"$PWD\"; echo $AURA_T_FOO"),
        "sub\nbar"
    );
}

#[test]
fn output_is_exact_and_stderr_follows_it() {
    let workspace = TempDir::new().unwrap();
    let mut session = Session::default();

    let ran = session.run(
        workspace.path(),
        "printf 'no newline'; echo oops >&2; false",
    );

    assert_eq!(ran.exit_code, 1);
    assert_eq!(ran.output, "no newline\noops\n");
    assert!(ran.cwd.is_some() && session.env.is_some(), "{ran:?}");
}

/// A kept folder removed since leaves the line in the project folder.
#[test]
fn a_folder_gone_since_runs_the_line_in_the_workspace() {
    let workspace = TempDir::new().unwrap();
    let sub = workspace.path().join("sub");
    std::fs::create_dir(&sub).unwrap();
    let mut session = Session::default();
    session.printed(workspace.path(), "cd sub");
    std::fs::remove_dir(&sub).unwrap();

    let home = workspace.path().file_name().unwrap().to_str().unwrap();
    assert_eq!(session.printed(workspace.path(), "basename \"$PWD\""), home);
}

#[test]
fn the_debug_of_a_line_shows_no_values() {
    let env = ShellEnv::parse(b"TOKEN=hunter2\0").unwrap();
    let line = MachineLine::new("ls", None, Some(&env));
    assert!(!format!("{line:?}").contains("hunter2"));
}
