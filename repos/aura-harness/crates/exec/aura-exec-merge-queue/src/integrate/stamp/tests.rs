#![allow(clippy::unwrap_used, clippy::expect_used)]

use super::*;
use crate::entry::{EntryId, MergeStatus};
use crate::Origin;

const TIMEOUT: Duration = Duration::from_secs(30);

/// `git <args>` in `dir`, as `t`, its commits dated `date`.
fn git_at(dir: &Path, date: &str, args: &[&str]) -> String {
    let out = std::process::Command::new("git")
        .args(args)
        .current_dir(dir)
        .env("GIT_AUTHOR_NAME", "t")
        .env("GIT_AUTHOR_EMAIL", "t@t")
        .env("GIT_COMMITTER_NAME", "t")
        .env("GIT_COMMITTER_EMAIL", "t@t")
        .env("GIT_AUTHOR_DATE", date)
        .env("GIT_COMMITTER_DATE", date)
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "git {args:?}: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    String::from_utf8_lossy(&out.stdout).trim().to_string()
}

fn commit_at(dir: &Path, file: &str, date: &str) -> String {
    std::fs::write(dir.join(file), file).unwrap();
    git_at(dir, date, &["add", "-A"]);
    git_at(dir, date, &["commit", "-qm", file]);
    git_at(dir, date, &["rev-parse", "HEAD"])
}

fn entry(head: &str) -> MergeEntry {
    MergeEntry {
        id: EntryId::from_seq(7),
        branch: "aura/a-rus1".to_string(),
        head: head.to_string(),
        remote: Some("origin".to_string()),
        origin: Origin::default(),
        status: MergeStatus::Running,
        enqueued_at: chrono::Utc::now(),
        pushed_at: None,
        started_at: None,
        finished_at: None,
        updated_at: None,
        attempts: 0,
        detail: None,
        merged: None,
        files: Vec::new(),
        commits: crate::commits::CommitLog::default(),
        commit_node: None,
        pr: None,
        failure: None,
        parked_at: None,
        superseded_by: None,
        tested_by: None,
        stages: Vec::new(),
        place: None,
    }
}

/// A repo whose `main` (dated ..1000) and `aura/a-rus1` (dated ..2000)
/// each added a file; returns their tips.
fn diverged(top: &Path) -> (String, String) {
    git_at(top, "1700000500 +0000", &["init", "-q", "-b", "main"]);
    commit_at(top, "README", "1700000500 +0000");
    git_at(
        top,
        "1700000500 +0000",
        &["checkout", "-q", "-b", "aura/a-rus1"],
    );
    let head = commit_at(top, "a.txt", "1700002000 +0000");
    git_at(top, "1700000500 +0000", &["checkout", "-q", "main"]);
    let base = commit_at(top, "b.txt", "1700001000 +0000");
    (base, head)
}

/// Merge `head` into `base` with `git merge` at the clock time `date`,
/// then restamp it; returns the merge `git` made and the restamped one.
async fn merge_and_restamp(top: &Path, base: &str, head: &str, date: &str) -> (String, String) {
    git_at(top, date, &["checkout", "-q", "--detach", base]);
    let said = format!("merged at {date}");
    git_at(top, date, &["merge", "-q", "--no-ff", "-m", &said, head]);
    let merged = git_at(top, date, &["rev-parse", "HEAD"]);
    let message = merge_message(&entry(head), None);
    let stamp = Stamp {
        base,
        head,
        message: &message,
        author: None,
    };
    let restamped = restamp(top, &stamp, TIMEOUT).await.unwrap();
    (merged, restamped)
}

#[tokio::test]
async fn two_merges_of_the_same_inputs_restamp_to_one_commit() {
    let dir = tempfile::tempdir().unwrap();
    let top = dir.path();
    let (base, head) = diverged(top);

    let (first_merge, first) = merge_and_restamp(top, &base, &head, "1700005000 +0000").await;
    let (second_merge, second) = merge_and_restamp(top, &base, &head, "1700009000 +0200").await;

    assert_ne!(first_merge, second_merge, "git's own merges differ");
    assert_eq!(first, second, "the restamped merges are one commit");
    assert_eq!(
        git_at(top, "1700000000 +0000", &["rev-parse", "HEAD"]),
        second
    );
    let shown = git_at(
        top,
        "1700000000 +0000",
        &["log", "-1", "--format=%P|%at|%ct|%an|%cn|%ce", &first],
    );
    assert_eq!(
        shown,
        format!("{base} {head}|1700002000|1700002000|aura merge queue|aura merge queue|merge-queue@aura.local"),
        "target then head; dated at the later parent; the queue's"
    );
    let tree = |commit: &str| {
        git_at(
            top,
            "1700000000 +0000",
            &["rev-parse", &format!("{commit}^{{tree}}")],
        )
    };
    assert_eq!(tree(&first), tree(&first_merge), "the tree is the merge's");
}

#[tokio::test]
async fn the_parents_are_the_base_then_the_head_whatever_is_newer() {
    let dir = tempfile::tempdir().unwrap();
    let top = dir.path();
    let (base, head) = diverged(top);
    // The base is now the newer side.
    git_at(top, "1700000000 +0000", &["checkout", "-q", "main"]);
    let newer = commit_at(top, "c.txt", "1700003000 +0000");

    let (_, merged) = merge_and_restamp(top, &newer, &head, "1700005000 +0000").await;

    let shown = git_at(
        top,
        "1700000000 +0000",
        &["log", "-1", "--format=%P|%ct", &merged],
    );
    assert_eq!(shown, format!("{newer} {head}|1700003000"));
    assert_ne!(base, newer);
}

#[tokio::test]
async fn the_author_is_the_credited_agent_and_the_queue_commits() {
    let dir = tempfile::tempdir().unwrap();
    let top = dir.path();
    let (base, head) = diverged(top);
    git_at(
        top,
        "1700000000 +0000",
        &["checkout", "-q", "--detach", &base],
    );
    git_at(
        top,
        "1700000000 +0000",
        &["merge", "-q", "--no-ff", "-m", "m", &head],
    );
    let agent = GitPerson {
        name: "RUS1 (aura)".to_string(),
        email: "bot@users.noreply.github.com".to_string(),
    };
    let message = merge_message(&entry(&head), None);
    let stamp = Stamp {
        base: &base,
        head: &head,
        message: &message,
        author: Some(&agent),
    };

    let merged = restamp(top, &stamp, TIMEOUT).await.unwrap();

    let shown = git_at(
        top,
        "1700000000 +0000",
        &["log", "-1", "--format=%an <%ae>|%ce", &merged],
    );
    assert_eq!(
        shown,
        "RUS1 (aura) <bot@users.noreply.github.com>|merge-queue@aura.local"
    );
}

#[test]
fn the_message_names_the_entry_in_its_trailer_and_credits_co_authors() {
    let head = "0123456789abcdef0123456789abcdef01234567";
    let plain = merge_message(&entry(head), None);
    assert_eq!(
        plain,
        format!(
            "Merge aura/a-rus1 (q7) through the merge queue\n\n\
             Aura-Queue-Entry: q7 aura/a-rus1 {head}"
        )
    );
    let credit = CommitCredit {
        author: None,
        co_authors: vec![GitPerson {
            name: "n3o".to_string(),
            email: "n3o@users.noreply.github.com".to_string(),
        }],
    };
    let credited = merge_message(&entry(head), Some(&credit));
    assert!(credited.starts_with(&plain), "{credited}");
    assert!(
        credited.contains("Co-authored-by: n3o <n3o@users.noreply.github.com>"),
        "{credited}"
    );
}
