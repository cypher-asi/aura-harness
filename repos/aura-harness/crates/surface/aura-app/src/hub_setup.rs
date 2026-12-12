//! `aura hub cloud-setup`: what aura-api runs, over boxd `Exec`, on a new
//! cloud hub's machine once this build is installed there
//! (`docs/aura-in-the-cloud.md` section 4, "Activation"). Each step runs
//! one of `aura-engine-cloud`'s `hub_host` scripts, so the hub's unit,
//! its checks and where its key and machine name go are written once,
//! here in the harness, and aura-api only calls them.
//!
//! ## Invariants
//!
//! - The hub's key and its machine's name arrive on stdin and go to the
//!   script's stdin; neither is ever on a command line or logged.
//! - `check` passes only when the checks' report gives no refusal: a
//!   report that can't be read fails, as `parse_hub_checks` fails closed.

use std::io::Write;
use std::process::{Command, Stdio};

use aura_engine_cloud::hub_host::{
    hub_checks_script, hub_key_file_script, install_hub_unit_script, parse_hub_checks,
    HUB_MACHINE_FILE, HUB_UNIT,
};

/// A step of setting up a cloud hub's machine.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SetupStep {
    /// Install and start the hub's unit (`aura-hub.service`).
    Unit,
    /// Check the hub: `--cloud`, user `aura-hub`, no sudo, no
    /// `local-shell`.
    Check,
    /// Write the key on stdin to the hub's `boxd.key`.
    KeyFile,
    /// Write the machine name on stdin to the hub's `machine` file.
    MachineFile,
}

/// Where a step's script reads its stdin from.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Input {
    /// These bytes.
    Bytes(Vec<u8>),
    /// This process's own stdin.
    Inherit,
    /// Nothing.
    Null,
}

/// The script `step` runs and what goes on its stdin.
#[must_use]
pub fn script(step: SetupStep) -> (String, Input) {
    match step {
        SetupStep::Unit => (
            install_hub_unit_script(),
            Input::Bytes(HUB_UNIT.as_bytes().to_vec()),
        ),
        SetupStep::Check => (hub_checks_script(), Input::Null),
        SetupStep::KeyFile => (hub_key_file_script(), Input::Inherit),
        SetupStep::MachineFile => (
            aura_engine_cloud::hub_host::activate::hub_machine_file_script(),
            Input::Inherit,
        ),
    }
}

/// Why a step failed.
#[derive(Debug, thiserror::Error)]
pub enum SetupError {
    /// The script couldn't be run.
    #[error("running the hub's {what} script: {source}")]
    Spawn {
        what: &'static str,
        #[source]
        source: std::io::Error,
    },
    /// The script exited with an error.
    #[error("the hub's {what} script exited with {code}")]
    Exit { what: &'static str, code: i32 },
    /// The hub isn't a cloud hub; the sentence says why.
    #[error("{0}")]
    Refused(String),
}

/// Run `step`; for [`SetupStep::Check`], what it found (`ok` or the
/// refusal) is printed to stdout too.
///
/// # Errors
/// [`SetupError`]: the script couldn't run or failed, or the check
/// refused.
pub fn run(step: SetupStep) -> Result<(), SetupError> {
    let what = name(step);
    let (script, input) = script(step);
    if step == SetupStep::Check {
        let out = output(&script, what)?;
        return match parse_hub_checks(&out).refusal() {
            None => {
                println!("ok");
                Ok(())
            }
            Some(refusal) => {
                println!("{refusal}");
                Err(SetupError::Refused(refusal))
            }
        };
    }
    status(&script, input, what)
}

fn name(step: SetupStep) -> &'static str {
    match step {
        SetupStep::Unit => "unit",
        SetupStep::Check => "checks",
        SetupStep::KeyFile => "key file",
        SetupStep::MachineFile => "machine file",
    }
}

fn spawn_error(what: &'static str) -> impl FnOnce(std::io::Error) -> SetupError {
    move |source| SetupError::Spawn { what, source }
}

/// Run `script`, its stdout captured.
fn output(script: &str, what: &'static str) -> Result<String, SetupError> {
    let out = Command::new("sh")
        .arg("-c")
        .arg(script)
        .stdin(Stdio::null())
        .output()
        .map_err(spawn_error(what))?;
    Ok(String::from_utf8_lossy(&out.stdout).into_owned())
}

/// Run `script` with `input` on its stdin, passing its output through.
fn status(script: &str, input: Input, what: &'static str) -> Result<(), SetupError> {
    let stdin = match input {
        Input::Bytes(_) => Stdio::piped(),
        Input::Inherit => Stdio::inherit(),
        Input::Null => Stdio::null(),
    };
    let mut child = Command::new("sh")
        .arg("-c")
        .arg(script)
        .stdin(stdin)
        .spawn()
        .map_err(spawn_error(what))?;
    if let (Input::Bytes(bytes), Some(mut pipe)) = (input, child.stdin.take()) {
        pipe.write_all(&bytes).map_err(spawn_error(what))?;
    }
    let done = child.wait().map_err(spawn_error(what))?;
    if done.success() {
        Ok(())
    } else {
        Err(SetupError::Exit {
            what,
            code: done.code().unwrap_or(-1),
        })
    }
}

/// Where [`SetupStep::MachineFile`] writes.
pub const MACHINE_FILE: &str = HUB_MACHINE_FILE;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_step_runs_its_script_with_the_right_stdin() {
        let (unit, input) = script(SetupStep::Unit);
        assert_eq!(unit, install_hub_unit_script());
        assert_eq!(input, Input::Bytes(HUB_UNIT.as_bytes().to_vec()));
        assert_eq!(script(SetupStep::Check), (hub_checks_script(), Input::Null));
        assert_eq!(
            script(SetupStep::KeyFile),
            (hub_key_file_script(), Input::Inherit)
        );
        let (machine, input) = script(SetupStep::MachineFile);
        assert!(machine.contains(MACHINE_FILE));
        assert_eq!(input, Input::Inherit);
    }

    #[test]
    fn a_script_that_fails_is_an_error_with_its_code() {
        let err = status("exit 3", Input::Null, "test").unwrap_err();
        assert!(matches!(err, SetupError::Exit { code: 3, .. }), "{err}");
        status("cat >/dev/null", Input::Bytes(b"key".to_vec()), "test").unwrap();
    }

    #[test]
    fn no_secret_goes_on_a_command_line() {
        for step in [SetupStep::KeyFile, SetupStep::MachineFile] {
            let (script, _) = script(step);
            assert!(script.contains("/dev/stdin"), "{script}");
        }
    }
}
