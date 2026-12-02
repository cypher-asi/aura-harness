//! The build check: `cargo build` of the running binary in its checkout,
//! with a time limit, and the error lines the user is shown when it
//! fails.

use super::SourceCheckout;
use aura_ui::events::BuildCheck;
use std::ffi::OsString;
use std::path::PathBuf;
use std::process::Stdio;
use std::time::Duration;

/// Longest a build check may run. A clean build of the workspace takes
/// minutes; one stuck longer than this is reported as failed.
pub const BUILD_TIMEOUT: Duration = Duration::from_secs(20 * 60);

/// Most error lines kept from a failed check.
const MAX_ERRORS: usize = 40;

/// Lines of output kept from a failed check that printed no error line.
const TAIL_LINES: usize = 20;

/// A command that checks the build, and where it runs.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BuildCommand {
    /// The program run: `$CARGO`, else `cargo`
    pub program: OsString,
    pub args: Vec<OsString>,
    /// The folder it runs in
    pub dir: PathBuf,
    pub timeout: Duration,
}

impl BuildCommand {
    /// `cargo build` of the `aura` binary in `checkout`, in the profile
    /// and target directory the running binary was built in, so it
    /// rebuilds the very file a restart starts.
    #[must_use]
    pub fn for_checkout(checkout: &SourceCheckout) -> Self {
        let program = std::env::var_os("CARGO").unwrap_or_else(|| OsString::from("cargo"));
        let mut args: Vec<OsString> = ["build", "--bin", "aura"]
            .into_iter()
            .map(OsString::from)
            .collect();
        args.extend(
            checkout
                .profile
                .cargo_args()
                .into_iter()
                .map(OsString::from),
        );
        args.push(OsString::from("--target-dir"));
        args.push(checkout.target_dir.clone().into_os_string());
        args.extend(
            ["--message-format", "short", "--color", "never"]
                .into_iter()
                .map(OsString::from),
        );
        Self {
            program,
            args,
            dir: checkout.root.clone(),
            timeout: BUILD_TIMEOUT,
        }
    }

    /// The command as the user is shown it: `cargo build --bin aura` and
    /// its profile flag, without the flags that only shape its output.
    #[must_use]
    pub fn shown(&self) -> String {
        let mut words = vec![std::path::Path::new(&self.program)
            .file_name()
            .unwrap_or(self.program.as_os_str())
            .to_string_lossy()
            .into_owned()];
        let mut args = self.args.iter().map(|arg| arg.to_string_lossy());
        while let Some(arg) = args.next() {
            match arg.as_ref() {
                "--target-dir" | "--message-format" | "--color" => {
                    args.next();
                }
                _ => words.push(arg.into_owned()),
            }
        }
        words.join(" ")
    }

    /// Run the check. Its process is killed when it runs past its time
    /// limit, or when this future is dropped.
    pub async fn run(&self) -> BuildCheck {
        let failed = |errors: Vec<String>| BuildCheck::Failed {
            command: self.shown(),
            errors,
        };
        let child = tokio::process::Command::new(&self.program)
            .args(&self.args)
            .current_dir(&self.dir)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .kill_on_drop(true)
            .spawn();
        let child = match child {
            Ok(child) => child,
            Err(e) => return failed(vec![format!("could not start the check: {e}")]),
        };
        match tokio::time::timeout(self.timeout, child.wait_with_output()).await {
            Ok(Ok(output)) if output.status.success() => BuildCheck::Passed,
            Ok(Ok(output)) => {
                let mut text = String::from_utf8_lossy(&output.stderr).into_owned();
                text.push_str(&String::from_utf8_lossy(&output.stdout));
                failed(error_lines(&text))
            }
            Ok(Err(e)) => failed(vec![format!("could not wait for the check: {e}")]),
            Err(_) => failed(vec![format!(
                "the check ran longer than {} minutes and was stopped",
                self.timeout.as_secs() / 60
            )]),
        }
    }
}

/// The lines of a failed build's `output` worth showing: its error
/// lines, at most [`MAX_ERRORS`], else its last [`TAIL_LINES`] lines.
#[must_use]
pub fn error_lines(output: &str) -> Vec<String> {
    let errors: Vec<String> = output
        .lines()
        .filter(|line| line.starts_with("error") || line.contains(": error"))
        .take(MAX_ERRORS)
        .map(str::to_string)
        .collect();
    if !errors.is_empty() {
        return errors;
    }
    let lines: Vec<&str> = output.lines().filter(|line| !line.is_empty()).collect();
    let skip = lines.len().saturating_sub(TAIL_LINES);
    lines.into_iter().skip(skip).map(str::to_string).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::power::Profile;

    fn checkout(profile: Profile) -> SourceCheckout {
        SourceCheckout {
            root: PathBuf::from("/src/aura"),
            target_dir: PathBuf::from("/build/target"),
            profile,
        }
    }

    /// A check that runs `script` under `sh` in a temporary folder.
    fn script(script: &str, timeout: Duration) -> BuildCommand {
        BuildCommand {
            program: OsString::from("sh"),
            args: vec![OsString::from("-c"), OsString::from(script)],
            dir: std::env::temp_dir(),
            timeout,
        }
    }

    #[test]
    fn the_check_builds_the_running_profile_into_its_target() {
        let command = BuildCommand::for_checkout(&checkout(Profile::Release));
        let args: Vec<String> = command
            .args
            .iter()
            .map(|arg| arg.to_string_lossy().into_owned())
            .collect();
        assert_eq!(
            args,
            [
                "build",
                "--bin",
                "aura",
                "--release",
                "--target-dir",
                "/build/target",
                "--message-format",
                "short",
                "--color",
                "never"
            ]
        );
        assert_eq!(command.dir, PathBuf::from("/src/aura"));
        assert!(command.shown().ends_with("build --bin aura --release"));
    }

    #[test]
    fn error_lines_keep_the_errors_else_the_tail() {
        let output = "   Compiling aura v0.1.0\nsrc/a.rs:3:5: error[E0425]: cannot find value `x`\nwarning: unused\nerror: could not compile `aura`\n";
        assert_eq!(
            error_lines(output),
            [
                "src/a.rs:3:5: error[E0425]: cannot find value `x`",
                "error: could not compile `aura`"
            ]
        );
        let many: String = (0..30).map(|n| format!("line {n}\n")).collect();
        let tail = error_lines(&many);
        assert_eq!(tail.len(), TAIL_LINES);
        assert_eq!(tail.last().map(String::as_str), Some("line 29"));
    }

    #[tokio::test]
    async fn a_passing_check_passes() {
        let check = script("exit 0", Duration::from_secs(30)).run().await;
        assert_eq!(check, BuildCheck::Passed);
    }

    #[tokio::test]
    async fn a_failing_check_reports_its_errors() {
        let check = script(
            "echo 'error: broken' >&2; exit 101",
            Duration::from_secs(30),
        )
        .run()
        .await;
        let BuildCheck::Failed { command, errors } = check else {
            panic!("the check failed");
        };
        assert_eq!(command, "sh -c echo 'error: broken' >&2; exit 101");
        assert_eq!(errors, ["error: broken"]);
    }

    #[tokio::test]
    async fn a_check_past_its_limit_is_stopped_and_failed() {
        let check = script("sleep 30", Duration::from_millis(100)).run().await;
        assert!(matches!(check, BuildCheck::Failed { .. }), "{check:?}");
    }
}
