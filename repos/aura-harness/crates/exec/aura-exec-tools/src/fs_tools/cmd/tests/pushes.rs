//! No push leaves `run_command`: typed ones are refused, and one a script
//! makes can't reach a network remote. Pushes to the target are refused
//! like any other.

use super::*;

/// A context that runs any command, shell scripts included.
fn open_ctx() -> (ToolContext, TempDir) {
    tool_ctx(command_config(crate::CommandPolicy {
        enabled: true,
        allow_shell: true,
        bypass_allowlists: true,
        ..Default::default()
    }))
}

fn git(dir: &Path, args: &[&str]) {
    let out = std::process::Command::new("git")
        .args(args)
        .current_dir(dir)
        .env("GIT_AUTHOR_NAME", "t")
        .env("GIT_AUTHOR_EMAIL", "t@t")
        .env("GIT_COMMITTER_NAME", "t")
        .env("GIT_COMMITTER_EMAIL", "t@t")
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "git {args:?}: {}",
        String::from_utf8_lossy(&out.stderr)
    );
}

#[tokio::test]
async fn a_typed_push_is_refused_and_points_at_git_ship() {
    let (ctx, _dir) = open_ctx();
    for input in [
        serde_json::json!({ "program": "git", "args": ["push", "origin", "main"] }),
        serde_json::json!({ "shell_script": "git push origin HEAD:main", "allow_shell": true }),
        serde_json::json!({ "shell_script": "git push -u origin aura/x", "allow_shell": true }),
    ] {
        let err = CmdRunTool
            .execute(&ctx, input.clone())
            .await
            .expect_err("refused");
        match err {
            ToolError::Forbidden(msg) => assert!(msg.contains("git_ship"), "{input}: {msg}"),
            other => panic!("{input}: expected Forbidden, got {other:?}"),
        }
    }
}

#[cfg(unix)]
#[tokio::test]
async fn a_script_still_pushes_to_a_local_repository() {
    let (ctx, dir) = open_ctx();
    let root = dir.path();
    git(root, &["init", "-q", "--bare", "origin.git"]);
    git(root, &["init", "-q", "-b", "main", "work"]);
    let work = root.join("work");
    git(&work, &["commit", "-q", "--allow-empty", "-m", "one"]);
    git(&work, &["remote", "add", "origin", "../origin.git"]);
    // What a test run through run_command does with its fixtures: the
    // guard must leave pushes to a repository on disk alone.
    let script = root.join("fixture.sh");
    std::fs::write(
        &script,
        format!("cd '{}' && git push -q origin main\n", work.display()),
    )
    .unwrap();
    let result = CmdRunTool
        .execute(
            &ctx,
            serde_json::json!({ "program": "sh", "args": [script.to_string_lossy()] }),
        )
        .await
        .expect("it runs");
    let stderr = String::from_utf8_lossy(&result.stderr);
    assert!(result.ok, "{stderr}");
    git(
        &root.join("origin.git"),
        &["rev-parse", "--verify", "refs/heads/main"],
    );
}

#[cfg(unix)]
#[tokio::test]
async fn commands_see_every_network_push_url_rewritten() {
    if std::process::Command::new("git")
        .arg("--version")
        .output()
        .is_err()
    {
        return;
    }
    let (ctx, _dir) = open_ctx();
    let result = CmdRunTool
        .execute(
            &ctx,
            serde_json::json!({ "shell_script": "git config --list", "allow_shell": true }),
        )
        .await
        .expect("it runs");
    let config = String::from_utf8_lossy(&result.stdout).to_lowercase();
    for scheme in ["https://", "http://", "ssh://", "git@"] {
        let line = format!("url.aura-blocked-push://use-git_ship/.pushinsteadof={scheme}");
        assert!(config.contains(&line), "{line} in:\n{config}");
    }
}
