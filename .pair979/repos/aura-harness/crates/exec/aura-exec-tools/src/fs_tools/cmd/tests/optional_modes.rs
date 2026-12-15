//! Old strict-normalized calls filled inactive command modes with blanks.

use super::*;
use serde_json::json;

fn context() -> (ToolContext, TempDir) {
    tool_ctx(command_config(crate::CommandPolicy {
        enabled: true,
        allow_shell: true,
        bypass_allowlists: true,
        ..crate::CommandPolicy::default()
    }))
}

#[tokio::test]
async fn a_direct_command_runs_with_an_empty_shell_placeholder() {
    let (ctx, _dir) = context();
    for shell in ["", " \n\t", "\u{200b}"] {
        let result = CmdRunTool
            .execute(
                &ctx,
                json!({
                    "program": "git", "args": ["--version"], "shell_script": shell,
                    "allow_shell": false
                }),
            )
            .await
            .unwrap();
        assert!(result.ok);
        assert!(String::from_utf8_lossy(&result.stdout).contains("git version"));
    }
}

#[tokio::test]
async fn a_shell_script_runs_with_an_empty_program_placeholder() {
    let (ctx, _dir) = context();
    let result = CmdRunTool
        .execute(
            &ctx,
            json!({
                "program": "", "args": [], "shell_script": "git --version", "allow_shell": true
            }),
        )
        .await
        .unwrap();
    assert!(result.ok);
    assert!(String::from_utf8_lossy(&result.stdout).contains("git version"));
}

#[tokio::test]
async fn nonempty_conflicting_modes_still_run_nothing() {
    let (ctx, dir) = context();
    let error = CmdRunTool
        .execute(
            &ctx,
            json!({
                "program": "git", "args": ["--version"],
                "shell_script": "echo should-not-run > conflict-ran", "allow_shell": true
            }),
        )
        .await
        .unwrap_err();
    assert!(matches!(error, ToolError::InvalidArguments(_)));
    assert!(!dir.path().join("conflict-ran").exists());
}

#[test]
fn an_empty_script_does_not_hide_the_legacy_command_alias() {
    let (ctx, _dir) = context();
    let args = super::super::args::parse_run_args(
        &json!({
            "shell_script": "", "command": "git --version"
        }),
        &ctx,
    );
    assert_eq!(args.shell_script.as_deref(), Some("git --version"));
}
