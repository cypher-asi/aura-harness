//! A member's checkpoints listed and recovered (acceptance 7), and their
//! refs deleted once the branch landed (acceptance 6).

use super::*;

const OTHER: &str = "cd34cd34cd34cd34cd34cd34cd34cd34cd34cd34cd34cd34cd34cd34cd34cd34";

/// Three checkpoints of one member on branch `work`: at 1, 2 and 3 s.
async fn three_checkpoints(fixture: &Fixture) -> (PathBuf, Vec<Saved>) {
    let repo = fixture.clone_as("member");
    git(&repo, &["checkout", "-q", "-b", "work"]);
    let mut saved = Vec::new();
    for n in 1..=3u64 {
        write(&repo, "notes.md", &format!("draft {n}\n"));
        saved.push(checkpoint(&repo, &request(n * 1_000)).await.expect("saved"));
    }
    (repo, saved)
}

#[tokio::test]
async fn every_checkpoint_of_a_member_is_listed_newest_first() {
    if !git_available() {
        return;
    }
    let fixture = Fixture::new();
    let (_, saved) = three_checkpoints(&fixture).await;
    let elsewhere = fixture.clone_as("coordinator-view");

    let listed = list_checkpoints(&elsewhere, MEMBER).await.expect("listed");

    let shas: Vec<&str> = listed.iter().map(|l| l.sha.as_str()).collect();
    let want: Vec<&str> = saved.iter().rev().map(|s| s.sha.as_str()).collect();
    assert_eq!(shas, want);
    assert_eq!(listed[0].branch, "work");
    assert_eq!(listed[0].files, 1);
}

#[tokio::test]
async fn an_older_checkpoint_recovered_for_another_member_is_what_it_restores() {
    if !git_available() {
        return;
    }
    let fixture = Fixture::new();
    let (_, saved) = three_checkpoints(&fixture).await;
    let desk = fixture.clone_as("desk");
    list_checkpoints(&desk, MEMBER).await.expect("listed");

    let adopted = adopt(&desk, &saved[0].sha, OTHER, 9_000)
        .await
        .expect("adopted");
    assert_eq!(adopted.refname, wip_ref(OTHER, "work"));

    let target = fixture.clone_as("target");
    let restored = restore(&target, OTHER).await;
    assert_eq!(restored.state, RestoreState::Restored, "{restored:?}");
    assert_eq!(read(&target, "notes.md"), "draft 1\n");
    assert_eq!(restored.at_ms, Some(9_000));
}

#[tokio::test]
async fn a_landed_branchs_checkpoint_refs_are_deleted_and_others_kept() {
    if !git_available() {
        return;
    }
    let fixture = Fixture::new();
    let (repo, _) = three_checkpoints(&fixture).await;
    let landed = git(&repo, &["rev-parse", "HEAD"]);
    let which = Which::Landed {
        branch: "work",
        head: &landed,
    };
    let project = fixture.clone_as("project");
    // C009: the exact branch tip landed, but the latest snapshot also
    // contains an uncommitted file. Another clone can still recover it.
    assert!(delete_refs(&project, which)
        .await
        .expect("checked")
        .is_empty());
    let target = fixture.clone_as("recover");
    assert_eq!(restore(&target, MEMBER).await.state, RestoreState::Restored);
    assert_eq!(read(&target, "notes.md"), "draft 3\n");
    git(&repo, &["add", "notes.md"]);
    git(&repo, &["commit", "-qm", "actual work"]);
    checkpoint(&repo, &request(4_000)).await.expect("saved");
    assert!(delete_refs(&project, which)
        .await
        .expect("checked")
        .is_empty());
    let head = git(&repo, &["rev-parse", "HEAD"]);
    git(&repo, &["checkout", "-q", "-b", "other"]);
    write(&repo, "notes.md", "other branch\n");
    checkpoint(&repo, &request(5_000)).await.expect("saved");
    let deleted = delete_refs(
        &project,
        Which::Landed {
            branch: "work",
            head: &head,
        },
    )
    .await
    .expect("deleted");

    assert_eq!(deleted, [wip_ref(MEMBER, "work")]);
    let left = git(
        &fixture.origin,
        &["for-each-ref", "--format=%(refname)", WIP_PREFIX],
    );
    assert_eq!(left, wip_ref(MEMBER, "other"));
    let gone = delete_refs(&project, Which::Member(MEMBER))
        .await
        .expect("deleted");
    assert_eq!(gone, [wip_ref(MEMBER, "other")]);
    assert!(git(&fixture.origin, &["for-each-ref", WIP_PREFIX]).is_empty());
}

#[test]
fn refs_match_by_branch_or_member() {
    let refname = "refs/aura/wip/ab12/aura/task-ab12";
    assert!(super::super::history::matches_ref(
        refname,
        Which::Landed {
            branch: "aura/task-ab12",
            head: ""
        }
    ));
    assert!(!super::super::history::matches_ref(
        refname,
        Which::Landed {
            branch: "task-ab12",
            head: ""
        }
    ));
    assert!(super::super::history::matches_ref(
        refname,
        Which::Member("ab12")
    ));
    assert!(!super::super::history::matches_ref(
        "refs/heads/main",
        Which::Member("ab12")
    ));
}
