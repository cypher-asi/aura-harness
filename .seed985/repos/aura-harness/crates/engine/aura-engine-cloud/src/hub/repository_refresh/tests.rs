//! Exercise the exact delivery script against a real clone. No GitHub traffic.
use super::*;
use std::path::Path;
use std::process::Command;

// get-url needs local config resolution, not transport access. Apply the same
// isolation to setup, assertions, and git processes started by the script.
fn offline_command(program: &str) -> Command {
    let mut command = Command::new(program);
    command
        .env("GIT_CONFIG_COUNT", "0")
        .env_remove("GIT_CONFIG_PARAMETERS")
        .env("GIT_CONFIG_GLOBAL", "/dev/null")
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .env("GIT_ALLOW_PROTOCOL", "");
    command
}

fn git(dir: &Path, args: &[&str]) -> String {
    let out = offline_command("git")
        .current_dir(dir)
        .args(args)
        .output()
        .unwrap();
    assert!(out.status.success(), "{:?}", out.stderr);
    String::from_utf8(out.stdout).unwrap().trim().into()
}

fn unpushed_commit(dir: &Path, old: &RepoRef) {
    git(dir, &["init", "-b", "main"]);
    git(dir, &["remote", "add", "origin", &old.https_url()]);
    git(
        dir,
        &[
            "-c",
            "user.name=test",
            "-c",
            "user.email=test@example.org",
            "commit",
            "--allow-empty",
            "-m",
            "unpushed",
        ],
    );
}

fn queued(
    dir: &Path,
    head: &str,
) -> (
    aura_exec_merge_queue::QueueStore,
    aura_exec_merge_queue::EntryId,
) {
    use aura_exec_merge_queue::{MergeRequest, QueueState, QueueStore, QueuedPush};
    let mut state = QueueState::default();
    let push = QueuedPush {
        branch: "main".into(),
        head: head.into(),
        remote: Some("origin".into()),
    };
    let entry = state
        .enqueue(
            MergeRequest {
                push,
                origin: Default::default(),
            },
            chrono::Utc::now(),
        )
        .id()
        .clone();
    let store = QueueStore::new(dir.join(".git/aura"));
    store.save(&state).unwrap();
    (store, entry)
}

#[test]
#[cfg(target_os = "linux")]
fn a_refresh_preserves_checkout_and_queue_and_refuses_a_push_override() {
    let temp = tempfile::tempdir().unwrap();
    let dir = temp.path().join("old-billing");
    std::fs::create_dir(&dir).unwrap();
    let old = RepoRef::from_full_name("example/old-billing").unwrap();
    let new = RepoRef::from_full_name("example/zpay").unwrap();
    unpushed_commit(&dir, &old);
    let head = git(&dir, &["rev-parse", "HEAD"]);
    let (queue, entry) = queued(&dir, &head);
    std::fs::write(dir.join("dirty"), "not committed").unwrap();
    let script = refresh_script(dir.to_str().unwrap(), std::slice::from_ref(&old), &new).unwrap();
    let run = || {
        offline_command("sh")
            .args(["-c", &script])
            .status()
            .unwrap()
            .success()
    };
    git(
        &dir,
        &[
            "config",
            "remote.origin.pushurl",
            "https://github.com/example/wrong",
        ],
    );
    assert!(!run());
    assert_eq!(git(&dir, &["remote", "get-url", "origin"]), old.https_url());
    git(&dir, &["config", "--unset", "remote.origin.pushurl"]);
    assert!(run());
    assert!(run(), "delivery can be retried after interruption");
    assert_eq!(
        git(&dir, &["remote", "get-url", "--push", "origin"]),
        new.https_url()
    );
    assert_eq!(git(&dir, &["rev-parse", "HEAD"]), head);
    let (mut resumed, corrupt) = queue.load().unwrap();
    assert!(corrupt.is_none());
    let claimed = resumed.claim_next(chrono::Utc::now()).unwrap();
    assert_eq!(claimed.id, entry);
    assert_eq!(claimed.head, head);
    assert_eq!(
        std::fs::read_to_string(dir.join("dirty")).unwrap(),
        "not committed"
    );
}

/// A second rename whose delivery stopped part way: one clone still has the
/// middle name. A retry from the binding as saved (and so as a restarted hub
/// reads it) still updates it, and a name never verified is refused.
#[test]
#[cfg(target_os = "linux")]
fn a_partial_second_rename_is_retried_from_the_saved_binding() {
    let temp = tempfile::tempdir().unwrap();
    let dir = temp.path().join("clone");
    std::fs::create_dir(&dir).unwrap();
    let name = |n: &str| RepoRef::from_full_name(&format!("example/{n}")).unwrap();
    let (first, middle, last) = (name("a"), name("b"), name("c"));
    unpushed_commit(&dir, &middle);
    let saved = RepoBinding {
        id: 9,
        canonical: middle.clone(),
        aliases: vec![first.clone()],
    }
    .renamed(last.clone());
    let saved: RepoBinding = serde_json::from_str(&serde_json::to_string(&saved).unwrap()).unwrap();
    let run = |known: &[RepoRef]| {
        let script = refresh_script(dir.to_str().unwrap(), known, &last).unwrap();
        offline_command("sh")
            .args(["-c", &script])
            .status()
            .unwrap()
            .success()
    };
    assert!(
        !run(std::slice::from_ref(&first)),
        "the middle name was never verified here"
    );
    assert!(run(&saved.known_names(&first)));
    assert_eq!(
        git(&dir, &["remote", "get-url", "origin"]),
        last.https_url()
    );
}
