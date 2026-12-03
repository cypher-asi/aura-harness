//! Git for the crate's tests, cut off from the machine's git config.
//!
//! A test's repos must come out the same on every machine: a user's or
//! runner's `init.defaultBranch`, commit signing, identity or init
//! template must not decide whether a test can make its commits.

use std::path::Path;
use std::process::Command;

/// `git` with no system or global config, new repos on `main` and a
/// fixed identity; add `-C` and the arguments to run it.
pub(crate) fn command() -> Command {
    let mut git = Command::new("git");
    git.env_remove("GIT_DIR")
        .env_remove("GIT_WORK_TREE")
        .env_remove("GIT_INDEX_FILE")
        .env("GIT_CONFIG_NOSYSTEM", "1")
        // Git's documented way to read no global config (Git for Windows
        // maps it to `nul`).
        .env("GIT_CONFIG_GLOBAL", "/dev/null")
        .env("GIT_TERMINAL_PROMPT", "0")
        .args(["-c", "init.defaultBranch=main"])
        .args(["-c", "user.name=t", "-c", "user.email=t@t"]);
    git
}

/// Run `git -C dir args` as [`command`] sets it up. Panics with git's own
/// words when it fails.
pub(crate) fn git(dir: &Path, args: &[&str]) {
    let output = command()
        .arg("-C")
        .arg(dir)
        .args(args)
        .output()
        .expect("run git");
    assert!(
        output.status.success(),
        "git {args:?} in {} failed ({}): {}",
        dir.display(),
        output.status,
        String::from_utf8_lossy(&output.stderr).trim()
    );
}
