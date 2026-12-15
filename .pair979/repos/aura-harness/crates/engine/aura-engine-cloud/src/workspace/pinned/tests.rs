use super::*;
use crate::{delta, test_git::git, workspace};

#[test]
fn cold_fetch_uses_only_the_canonical_url_and_exact_object() {
    let origin = tempfile::tempdir().expect("origin");
    let machine = tempfile::tempdir().expect("builder");
    let dir = origin.path();
    git(dir, &["init", "-q", "-b", "main"]);
    git(dir, &["commit", "--allow-empty", "-qm", "pin"]);
    let commit = delta::head_commit(dir).expect("pin");
    git(dir, &["commit", "--allow-empty", "-qm", "moved"]);
    let url = "https://github.com/example/project.git";
    let script = fetch(
        "https://user:secret@github.com/example/project",
        &commit,
        true,
    )
    .expect("fetch");
    assert!(!script.contains("secret"));
    assert!(fetch("file:///local", &commit, true).is_none());
    assert!(fetch(url, "main", true).is_none());
    let run = |command: &str| {
        std::process::Command::new("sh")
            .args(["-c", command])
            .env("AURA_WORKSPACE", machine.path())
            .env("GIT_ALLOW_PROTOCOL", "file")
            .env("GIT_CONFIG_GLOBAL", "/dev/null")
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .env("GIT_CONFIG_COUNT", "1")
            .env(
                "GIT_CONFIG_KEY_0",
                format!("url.{}.insteadOf", dir.display()),
            )
            .env("GIT_CONFIG_VALUE_0", url)
            .output()
            .expect("sh")
    };
    let missing = fetch(url, &"f".repeat(40), true).expect("missing");
    assert!(!run(&missing).status.success());
    assert!(machine.path().read_dir().expect("empty").next().is_none());
    let fetched = run(&script);
    assert!(fetched.status.success(), "{fetched:?}");
    let upstream = "refs/remotes/origin/main";
    let checkout = workspace::update_snapshot_in_place(&commit, Some(upstream)).expect("checkout");
    assert!(run(&checkout).status.success());
    assert_eq!(delta::head_commit(machine.path()).expect("head"), commit);
    assert_eq!(
        delta::resolve_commit(machine.path(), upstream),
        Some(commit)
    );
    assert!(delta::origin_url(machine.path()).is_none());
}
