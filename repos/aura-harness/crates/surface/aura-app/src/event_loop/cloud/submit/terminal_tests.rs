//! What a cloud agent's terminal shows of a command run on its machine.

use super::terminal::finished;
use aura_engine_cloud::{CloudError, CloudResult, ExecOutput};
use aura_ui::UiCommand;

fn ran(exit_code: i32, stdout: &str, stderr: &str) -> ExecOutput {
    ExecOutput {
        exit_code,
        stdout: stdout.as_bytes().to_vec(),
        stderr: stderr.as_bytes().to_vec(),
    }
}

/// What the terminal is sent for `ran`: its output and exit code.
fn shown(ran: CloudResult<ExecOutput>) -> (String, Option<i32>) {
    match finished(ran) {
        UiCommand::CommandFinished { output, exit_code } => (output, exit_code),
        other => panic!("not a finished command: {other:?}"),
    }
}

#[test]
fn a_command_on_a_machine_ends_in_the_terminal_as_a_shell_shows_it() {
    let cases = [
        ("output only", ran(0, "hi\n", ""), "hi\n", None),
        ("nothing printed", ran(0, "", ""), "", None),
        (
            "stderr after stdout",
            ran(0, "out", "warn\n"),
            "out\nwarn\n",
            None,
        ),
        (
            "a failure keeps its code",
            ran(2, "", "ls: no such file\n"),
            "ls: no such file\n",
            Some(2),
        ),
    ];
    for (case, output, text, exit_code) in cases {
        assert_eq!(shown(Ok(output)), (text.to_string(), exit_code), "{case}");
    }
}

#[test]
fn a_call_that_never_ran_the_command_reads_as_the_shells_error() {
    let err = CloudError::NotFound {
        what: "machine",
        name: "aura-x".into(),
    };
    let why = err.to_string();
    assert_eq!(shown(Err(err)), (format!("aura: {why}\n"), None));
}
