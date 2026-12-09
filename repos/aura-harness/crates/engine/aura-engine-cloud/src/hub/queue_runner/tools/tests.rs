//! Runs [`TOOLS_SCRIPT`] under `sh` on this machine. It lives in a tests
//! file, not inline in `tools.rs`, because the invariant check's `sh` band
//! tells tests apart by path only (docs/invariants.md §1).

use super::*;

/// [`TOOLS_SCRIPT`] in `home`, with `sudo` and `uname` stubbed and
/// nothing reachable; its output, or `None` when it failed.
fn run_in(home: &std::path::Path) -> Option<String> {
    let stubs = home.join("stubs");
    std::fs::create_dir_all(&stubs).ok()?;
    for (name, body) in [("sudo", "exit 0"), ("curl", "exit 7")] {
        let path = stubs.join(name);
        std::fs::write(&path, format!("#!/bin/sh\n{body}\n")).ok()?;
        make_executable(&path);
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

fn make_executable(path: &std::path::Path) {
    use std::os::unix::fs::PermissionsExt;
    let _ = std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o755));
}

#[test]
fn a_runner_with_nextest_downloads_nothing() {
    let home = tempfile::tempdir().expect("temp dir");
    let bin = home.path().join(".cargo/bin");
    std::fs::create_dir_all(&bin).expect("cargo bin");
    let nextest = bin.join("cargo-nextest");
    std::fs::write(&nextest, "#!/bin/sh\necho 'cargo-nextest 0.9.99'\n").expect("stub");
    make_executable(&nextest);
    let said = run_in(home.path()).expect("the script passes without a download");
    assert_eq!(said.trim(), "cargo-nextest 0.9.99");
}

#[test]
fn a_failed_download_fails_the_script() {
    let home = tempfile::tempdir().expect("temp dir");
    assert_eq!(run_in(home.path()), None);
}
