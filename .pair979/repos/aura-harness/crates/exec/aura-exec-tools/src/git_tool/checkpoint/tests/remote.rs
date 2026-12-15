//! Pushing checkpoints: confirmed on the remote, chained, refused with the
//! unsaved work listed (acceptance 2).

use super::super::remote::{classify, Refusal};
use super::*;

#[tokio::test]
async fn a_checkpoint_is_confirmed_on_the_remote_and_the_branch_is_left_alone() {
    if !git_available() {
        return;
    }
    let fixture = Fixture::new();
    let repo = fixture.clone_as("a");
    git(&repo, &["checkout", "-q", "-b", "aura/task-ab12"]);
    write(&repo, "lib.rs", "fn main() { work(); }\n");
    commit_all(&repo, "work");
    write(&repo, "README.md", "more\n");

    let first = checkpoint(&repo, &request(1_000)).await.expect("saved");

    let refname = wip_ref(MEMBER, "aura/task-ab12");
    assert_eq!(first.refname, refname);
    assert_eq!(git(&fixture.origin, &["rev-parse", &refname]), first.sha);
    assert_eq!(
        git(&fixture.origin, &["rev-parse", &format!("{}^1", first.sha)]),
        git(&repo, &["rev-parse", "HEAD"])
    );
    let branches = git(&fixture.origin, &["branch", "--list"]);
    assert!(
        !branches.contains("aura/task"),
        "no branch is pushed: {branches}"
    );
    assert_eq!(first.ahead.len(), 1, "{:?}", first.ahead);
    assert!(!first.unchanged && !first.regressed);

    let again = checkpoint(&repo, &request(2_000)).await.expect("saved");
    assert!(again.unchanged, "{again:?}");
    assert_eq!(again.sha, first.sha);

    write(&repo, "README.md", "even more\n");
    let next = checkpoint(&repo, &request(3_000)).await.expect("saved");
    assert_eq!(
        git(&fixture.origin, &["rev-parse", &format!("{}^2", next.sha)]),
        first.sha,
        "chained"
    );
}

#[tokio::test]
async fn another_machines_checkpoint_is_chained_onto_not_overwritten() {
    if !git_available() {
        return;
    }
    let fixture = Fixture::new();
    let old = fixture.clone_as("old");
    git(&old, &["checkout", "-q", "-b", "work"]);
    write(&old, "a.txt", "a\n");
    commit_all(&old, "unpushed");
    let first = checkpoint(&old, &request(1_000)).await.expect("saved");

    // The branch reset to main on a new machine, as a placement did.
    let new = fixture.clone_as("new");
    git(&new, &["checkout", "-q", "-b", "work"]);
    write(&new, "b.txt", "b\n");
    let second = checkpoint(&new, &request(2_000)).await.expect("saved");

    assert!(second.regressed, "{second:?}");
    assert!(second.attempts >= 2, "{second:?}");
    let refname = wip_ref(MEMBER, "work");
    assert_eq!(git(&fixture.origin, &["rev-parse", &refname]), second.sha);
    assert_eq!(
        git(
            &fixture.origin,
            &["rev-parse", &format!("{}^2", second.sha)]
        ),
        first.sha
    );
}

#[tokio::test]
async fn a_push_the_remote_refuses_fails_with_the_unsaved_work_listed() {
    if !git_available() {
        return;
    }
    let fixture = Fixture::new();
    let repo = fixture.clone_as("a");
    git(&repo, &["checkout", "-q", "-b", "work"]);
    for n in 0..3 {
        write(&repo, "lib.rs", &format!("// {n}\n"));
        commit_all(&repo, &format!("commit {n}"));
    }
    write(&repo, "README.md", "dirty\n");
    git(
        &repo,
        &[
            "config",
            "remote.origin.receivepack",
            "echo 'fatal: Authentication failed' >&2; false",
        ],
    );

    let failed = checkpoint(&repo, &request(1_000))
        .await
        .expect_err("refused");

    assert_eq!(failed.kind, FailKind::Auth, "{failed:?}");
    assert_eq!(failed.attempts, 1, "auth is not retried");
    assert_eq!(failed.ahead.len(), 3, "{failed:?}");
    assert_eq!(&*failed.dirty, [" M README.md"]);
    assert_eq!(failed.branch.as_deref(), Some("work"));
    assert!(failed.has_work());
}

#[tokio::test]
async fn a_workspace_without_origin_says_so() {
    if !git_available() {
        return;
    }
    let fixture = Fixture::new();
    let repo = fixture.clone_as("a");
    git(&repo, &["remote", "remove", "origin"]);
    let failed = checkpoint(&repo, &request(1_000))
        .await
        .expect_err("no origin");
    assert_eq!(failed.kind, FailKind::NoOrigin);
}

#[test]
fn refusals_are_classified() {
    let cases = [
        ("! [rejected] abc -> refs/aura/wip/x (fetch first)", Refusal::Moved),
        ("remote: error: GH013: Repository rule violations found ... push protection", Refusal::Failed(FailKind::SecretRejected)),
        ("remote: error: GH001: Large files detected", Refusal::Failed(FailKind::Size)),
        ("fatal: unable to access 'https://github.com/o/r/': The requested URL returned error: 403", Refusal::Failed(FailKind::Auth)),
        ("fatal: unable to access 'https://github.com/o/r/': Could not resolve host: github.com", Refusal::Failed(FailKind::Network)),
        ("error: something odd", Refusal::Failed(FailKind::Other)),
    ];
    for (stderr, want) in cases {
        assert_eq!(classify(stderr), want, "{stderr}");
    }
}
