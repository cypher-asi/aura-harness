//! Runs [`TOOLS_SCRIPT`] under `sh` on this machine. It lives in a tests
//! file, not inline in `tools.rs`, because the invariant check's `sh` band
//! tells tests apart by path only (docs/invariants.md §1).

use super::*;

/// [`TOOLS_SCRIPT`] in `home`, with `sudo` stubbed and nothing
/// reachable; its output, or `None` when it failed.
fn run_in(home: &std::path::Path) -> Option<String> {
    let stubs = home.join("stubs");
    std::fs::create_dir_all(&stubs).ok()?;
    for (name, body) in [("sudo", "exit 0"), ("curl", "exit 7")] {
        stub(&stubs.join(name), body);
    }
    let path = format!(
        "{}:{}",
        stubs.display(),
        std::env::var("PATH").unwrap_or_default()
    );
    let out = std::process::Command::new("sh")
        .args(["-c", TOOLS_SCRIPT])
        .env("HOME", home)
        .env_remove("CARGO_HOME")
        .env("PATH", path)
        .output()
        .ok()?;
    out.status
        .success()
        .then(|| String::from_utf8_lossy(&out.stdout).into_owned())
}

/// An executable shell script at `path` running `body`.
fn stub(path: &std::path::Path, body: &str) {
    use std::os::unix::fs::PermissionsExt;
    std::fs::write(path, format!("#!/bin/sh\n{body}\n")).expect("stub");
    let _ = std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o755));
}

/// `home`'s cargo `bin` with the tools `tools` in it.
fn with_tools(home: &std::path::Path, tools: &[&str]) {
    let bin = home.join(".cargo/bin");
    std::fs::create_dir_all(&bin).expect("cargo bin");
    for tool in tools {
        stub(
            &bin.join(format!("cargo-{tool}")),
            &format!("echo '{tool} 0.9.99'"),
        );
    }
}

#[test]
fn a_runner_with_every_tool_downloads_nothing() {
    let home = tempfile::tempdir().expect("temp dir");
    with_tools(home.path(), &["nextest", "machete", "deny", "hakari"]);
    let said = run_in(home.path()).expect("the script passes without a download");
    assert_eq!(said.trim(), "nextest 0.9.99");
    assert_eq!(installed(&said), None);
}

#[test]
fn a_failed_download_fails_the_script() {
    let home = tempfile::tempdir().expect("temp dir");
    assert_eq!(run_in(home.path()), None);
}

#[test]
fn a_missing_policy_tool_is_installed_through_binstall() {
    let home = tempfile::tempdir().expect("temp dir");
    with_tools(home.path(), &["nextest", "machete"]);
    assert_eq!(run_in(home.path()), None, "binstall can't be downloaded");
    let bin = home.path().join(".cargo/bin");
    let asked = home.path().join("asked");
    stub(
        &bin.join("cargo-binstall"),
        &format!("echo \"$@\" > '{}'", asked.display()),
    );
    let said = run_in(home.path()).expect("the script passes with binstall");
    assert_eq!(installed(&said), Some("cargo-deny cargo-hakari"));
    let asked = std::fs::read_to_string(asked).expect("binstall ran");
    assert!(
        asked.trim().ends_with(" cargo-deny cargo-hakari"),
        "{asked}"
    );
}
