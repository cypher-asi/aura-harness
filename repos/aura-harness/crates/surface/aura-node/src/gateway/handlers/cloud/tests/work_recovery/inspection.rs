//! What an inspection lists as unpushed. A managed checkout is seeded from
//! a bundle: it has no remote, only the commit it was seeded with.
use super::*;
use aura_engine_cloud::workspace::HUB_HEAD_REF;

/// A checkout as the seed leaves it: three commits of history, no remote,
/// the member's branch and the seed ref at the seeded commit.
fn seeded() -> (TempDir, PathBuf) {
    let tmp = tempdir().unwrap();
    let ws = tmp.path().canonicalize().unwrap().join("ws");
    fs::create_dir(&ws).unwrap();
    git(&ws, &["init", "-q", "-b", "aura/member"]);
    git(&ws, &["config", "user.name", "test"]);
    git(&ws, &["config", "user.email", "test@example.invalid"]);
    for name in ["one", "two", "three"] {
        commit(&ws, name);
    }
    git(&ws, &["update-ref", HUB_HEAD_REF, "HEAD"]);
    (tmp, ws)
}

fn commit(ws: &Path, name: &str) {
    fs::write(ws.join(name), name).unwrap();
    git(ws, &["add", name]);
    git(ws, &["commit", "-qm", name]);
}

async fn inspect(ws: &Path) -> Result<(Vec<String>, Vec<String>), StatusCode> {
    let request = WorkRequest::Inspect {
        member: MEMBER.into(),
    };
    match operate(ws, request, NODE, Path::new("/dev/null/recovery.sock")).await {
        Ok(WorkReply::Inspection {
            uncommitted,
            unpushed,
        }) => Ok((uncommitted, unpushed)),
        Ok(WorkReply::Recovery { .. }) => panic!("not an inspection"),
        Err((status, _)) => Err(status),
    }
}

fn subjects(unpushed: &[String]) -> Vec<&str> {
    unpushed
        .iter()
        .map(|line| line.split_once(' ').unwrap().1)
        .collect()
}

#[tokio::test]
async fn a_freshly_seeded_checkout_has_no_unpushed_commits() {
    let (_tmp, ws) = seeded();
    assert_eq!(git(&ws, &["for-each-ref", "refs/remotes"]), "");
    assert_eq!(inspect(&ws).await, Ok((Vec::new(), Vec::new())));
}

#[tokio::test]
async fn only_work_made_on_the_seeded_checkout_is_listed() {
    let (_tmp, ws) = seeded();
    commit(&ws, "mine");
    git(&ws, &["checkout", "-q", "-b", "aura/second-task", "HEAD~1"]);
    commit(&ws, "other branch");
    git(&ws, &["checkout", "-q", "aura/member"]);
    fs::write(ws.join("draft"), "not committed").unwrap();
    fs::write(ws.join("one"), "edited").unwrap();

    let (uncommitted, unpushed) = inspect(&ws).await.unwrap();
    assert_eq!(uncommitted, [" M one", "?? draft"]);
    let mut listed = subjects(&unpushed);
    listed.sort_unstable();
    assert_eq!(listed, ["mine", "other branch"]);
}

#[tokio::test]
async fn a_commit_is_unpushed_until_a_remote_has_it() {
    let f = Fixture::new();
    commit(&f.ws, "local only");
    let (_, unpushed) = inspect(&f.ws).await.unwrap();
    assert_eq!(subjects(&unpushed), ["local only"]);
    git(&f.ws, &["push", "-q", "origin", "main"]);
    assert_eq!(inspect(&f.ws).await, Ok((Vec::new(), Vec::new())));
}

#[tokio::test]
async fn a_checkout_with_nothing_to_compare_against_is_not_inspected() {
    let (_tmp, ws) = seeded();
    git(&ws, &["update-ref", "-d", HUB_HEAD_REF]);
    assert_eq!(inspect(&ws).await, Err(StatusCode::CONFLICT));
    // A stale checkpoint ref is not evidence that anything left the machine.
    git(&ws, &["update-ref", REFERENCE, "HEAD"]);
    assert_eq!(inspect(&ws).await, Err(StatusCode::CONFLICT));
}

/// A checkpoint with no broker to take it, as every machine without the
/// host's recovery service answers.
async fn refused_checkpoint(ws: &Path) -> Result<Report, StatusCode> {
    match operate(ws, save(), NODE, Path::new("/dev/null/recovery.sock")).await {
        Ok(WorkReply::Recovery { report }) => Ok(report),
        Ok(WorkReply::Inspection { .. }) => panic!("not a recovery report"),
        Err((status, _)) => Err(status),
    }
}

#[tokio::test]
async fn a_refused_checkpoint_of_an_idle_checkout_says_it_holds_nothing() {
    let (_tmp, ws) = seeded();
    let Ok(Report::Failed(failed)) = refused_checkpoint(&ws).await else {
        panic!("a checkpoint without a broker is never saved")
    };
    assert!(failed.message.contains("recovery access unavailable"));
    assert_eq!(failed.branch.as_deref(), Some("aura/member"));
    assert_eq!(failed.head, Some(git(&ws, &["rev-parse", "HEAD"])));
    assert!(!failed.has_work(), "{failed:?}");
}

#[tokio::test]
async fn a_refused_checkpoint_lists_the_work_it_did_not_save() {
    let (_tmp, ws) = seeded();
    commit(&ws, "mine");
    fs::write(ws.join("draft"), "not committed").unwrap();
    let Ok(Report::Failed(failed)) = refused_checkpoint(&ws).await else {
        panic!("a checkpoint without a broker is never saved")
    };
    assert_eq!(subjects(&failed.ahead), ["mine"]);
    assert_eq!(*failed.dirty, ["?? draft".to_owned()]);
    assert!(failed.has_work());
}

#[tokio::test]
async fn a_refused_checkpoint_of_an_unreadable_checkout_says_nothing_of_it() {
    let (_tmp, ws) = seeded();
    git(&ws, &["update-ref", "-d", HUB_HEAD_REF]);
    assert_eq!(
        refused_checkpoint(&ws).await.err(),
        Some(StatusCode::PRECONDITION_FAILED)
    );
    let restore = operate(&ws, restore(), NODE, Path::new("/dev/null/recovery.sock")).await;
    assert_eq!(
        restore.err().map(|e| e.0),
        Some(StatusCode::PRECONDITION_FAILED)
    );
}

/// The hub stands in for the remote a seeded checkout lacks: what it
/// published and the target's commits it sent are saved off the machine.
#[tokio::test]
async fn a_published_branch_and_the_target_the_hub_sent_are_not_unpushed() {
    let (_tmp, ws) = seeded();
    commit(&ws, "shipped");
    git(&ws, &["update-ref", "refs/aura/published/aura/member", "HEAD"]);
    assert_eq!(inspect(&ws).await, Ok((Vec::new(), Vec::new())));

    // The target moved on; the hub sent it and the ship merged it.
    git(&ws, &["checkout", "-q", "-b", "elsewhere", HUB_HEAD_REF]);
    commit(&ws, "landed");
    git(&ws, &["update-ref", "refs/aura/target/main", "HEAD"]);
    git(&ws, &["checkout", "-q", "aura/member"]);
    git(&ws, &["branch", "-q", "-D", "elsewhere"]);
    git(&ws, &["merge", "-q", "--no-edit", "refs/aura/target/main"]);
    commit(&ws, "mine");
    let (_, unpushed) = inspect(&ws).await.unwrap();
    let listed = subjects(&unpushed);
    assert!(listed.contains(&"mine"), "{listed:?}");
    assert!(!listed.contains(&"landed"), "{listed:?}");
    assert!(!listed.contains(&"shipped"), "{listed:?}");
}
