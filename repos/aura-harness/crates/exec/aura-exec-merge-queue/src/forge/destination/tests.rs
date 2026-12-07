
use super::*;

#[test]
fn same_label_is_not_evidence_against_a_changed_id() {
    assert!(verify_id(42, 43).is_err());
    assert!(verify_id(42, 42).is_ok());
}

#[cfg(unix)]
#[tokio::test]
async fn resumed_forge_refuses_a_push_override_and_accepts_a_verified_rename() {
    use crate::forge::Forge;
    let dir = tempfile::tempdir().unwrap();
    let top = dir.path();
    let git = |args: &[&str]| {
        assert!(std::process::Command::new("git")
            .current_dir(top)
            .args(args)
            .status()
            .unwrap()
            .success());
    };
    git(&["init", "--quiet"]);
    git(&[
        "remote",
        "add",
        "origin",
        "https://github.com/o/renamed.git",
    ]);
    git(&[
        "remote",
        "set-url",
        "--push",
        "origin",
        "https://github.com/o/other.git",
    ]);
    let gh = top.join("gh");
    let writes = top.join("writes");
    aura_core_types::test_support::write_executable(&gh, &format!(
            "#!/bin/sh\ncase \"$1:$4\" in api:repos/o/renamed) echo 42;; api:repos/o/other) echo 43;; pr:*) cat >/dev/null; echo \"$*\" >> '{}' ;; *) exit 1;; esac\n", writes.display()
        )).unwrap();
    let forge = GhForge::new(RepoSlug::from_remote_url("https://github.com/o/old").unwrap())
        .with_runner_destination(top.to_owned(), "origin".into(), 42)
        .with_program(gh);
    assert!(forge.comment(1, "fixture").await.is_err());
    assert!(!writes.exists());
    git(&[
        "remote",
        "set-url",
        "--push",
        "origin",
        "https://github.com/o/renamed.git",
    ]);
    forge.comment(1, "fixture").await.unwrap();
    assert!(std::fs::read_to_string(writes)
        .unwrap()
        .contains("--repo o/renamed"));
}

/// A fake `gh` that checks, at the ID lookup and at the write, that it
/// runs under a shared lock and no refresh holds it.
#[cfg(target_os = "linux")]
fn lock_probing_gh(top: &Path) -> std::path::PathBuf {
    let gh = top.join("gh");
    aura_core_types::test_support::write_executable(
        &gh,
        r#"#!/bin/sh
set -eu
cd "$(dirname "$0")"
flock -sn .git/aura-repository.lock true
if flock -xn .git/aura-repository.lock true; then exit 1; fi
case "$1" in
  api) echo 42 ;;
  pr) cat >/dev/null; echo "$*" > writes ;;
  *) exit 1 ;;
esac
"#,
    )
    .unwrap();
    gh
}

/// An exclusive refresh wins first. Both names resolve to the *same* ID,
/// so only resolving the URL under the lock prevents using the stale name.
#[cfg(target_os = "linux")]
#[tokio::test]
async fn concurrent_refresh_routes_the_waiting_write_to_the_new_name() {
    use crate::{forge::Forge, lock::FileLock};
    use std::time::Duration;

    let dir = tempfile::tempdir().unwrap();
    let top = dir.path();
    let git = |args: &[&str]| {
        assert!(std::process::Command::new("git")
            .current_dir(top)
            .args(args)
            .status()
            .unwrap()
            .success());
    };
    let old = "https://github.com/o/old.git";
    git(&["init", "--quiet"]);
    git(&["remote", "add", "origin", old]);
    // This fixture never runs git push. Use explicit push URLs so a
    // developer's global pushInsteadOf rule cannot redirect the probe.
    git(&["remote", "set-url", "--push", "origin", old]);
    let lock = top.join(".git/aura-repository.lock");
    let refresh = FileLock::try_exclusive(&lock).unwrap().unwrap();
    let gh = lock_probing_gh(top);
    let forge = GhForge::new(RepoSlug::from_remote_url(old).unwrap())
        .with_runner_destination(top.to_owned(), "origin".into(), 42)
        .with_program(gh);
    let write = forge.comment(1, "fixture");
    tokio::pin!(write);
    assert!(tokio::time::timeout(Duration::from_millis(100), &mut write)
        .await
        .is_err());
    let new = "https://github.com/o/new.git";
    git(&["remote", "set-url", "origin", new]);
    git(&["remote", "set-url", "--push", "origin", new]);
    drop(refresh);
    write.await.unwrap();
    assert!(std::fs::read_to_string(top.join("writes"))
        .unwrap()
        .contains("--repo o/new"));
}

#[test]
fn refuses_ambiguous_push_destinations() {
    let good = "https://github.com/o/r.git";
    assert!(push_slug(good).is_ok());
    assert!(push_slug(&format!("{good}\n{good}")).is_err());
    assert!(push_slug("file:///tmp/o/r.git").is_err());
}
