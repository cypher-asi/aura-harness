//! `git_ship` pulls a target that moved a folder into a branch that added
//! a file in the old folder: the file goes into the new folder, with no
//! conflict to resolve (`aura_exec_merge_queue::MERGE_ACROSS_MOVES`).

use super::*;
use crate::git_tool::{git_ship_impl, ShipRequest};

fn request(message: &str) -> ShipRequest<'_> {
    ShipRequest {
        message,
        target: "main",
        push: PushTarget::default(),
        timeout: Duration::from_secs(20),
        push_policy: PushPolicy::single(Duration::from_secs(20)),
        task: None,
        credit: None,
    }
}

#[tokio::test]
async fn a_file_added_before_a_folder_moved_lands_in_the_moved_folder() {
    if !git_available() {
        return;
    }
    let (_parent, repo, origin) = repo_with_bare_origin().await;
    std::fs::create_dir_all(repo.join("changelog.d")).unwrap();
    std::fs::write(repo.join("changelog.d/README.md"), "How\n").unwrap();
    std::fs::write(repo.join("changelog.d/old.md"), "### Old\n").unwrap();
    git(&repo, &["add", "-A"]).await;
    git(&repo, &["commit", "-qm", "fragments"]).await;
    git(&repo, &["push", "-q", "origin", "HEAD:refs/heads/main"]).await;

    // main moves the folder; the branch, from before, adds a fragment.
    git(&repo, &["checkout", "-q", "-b", "mover"]).await;
    std::fs::create_dir_all(repo.join("repos/aura-harness")).unwrap();
    git(
        &repo,
        &["mv", "changelog.d", "repos/aura-harness/changelog.d"],
    )
    .await;
    git(&repo, &["commit", "-qm", "move"]).await;
    git(&repo, &["push", "-q", "origin", "HEAD:refs/heads/main"]).await;
    git(&repo, &["checkout", "-q", "work"]).await;
    std::fs::write(repo.join("changelog.d/mine.md"), "### Mine\n").unwrap();

    git_ship_impl(&repo, request("my fragment")).await.unwrap();
    assert!(
        repo.join("repos/aura-harness/changelog.d/mine.md")
            .is_file(),
        "the fragment followed its folder"
    );
    assert!(
        !repo.join("changelog.d").exists(),
        "nothing left in the old folder"
    );
    let _ = origin;
}

#[tokio::test]
async fn a_new_file_follows_its_folder_when_main_moved_it_from_the_top() {
    if !git_available() {
        return;
    }
    let (_parent, repo, _origin) = repo_with_bare_origin().await;
    std::fs::create_dir_all(repo.join("crates/q/src")).unwrap();
    std::fs::write(repo.join("crates/q/src/link.rs"), "a\n").unwrap();
    git(&repo, &["add", "-A"]).await;
    git(&repo, &["commit", "-qm", "crate"]).await;
    git(&repo, &["push", "-q", "origin", "HEAD:refs/heads/main"]).await;

    // main moves `crates/` under `repos/h/`; the branch, from before it,
    // adds a file in a new folder and declares it in the file beside it.
    git(&repo, &["checkout", "-q", "-b", "mover"]).await;
    std::fs::create_dir_all(repo.join("repos/h")).unwrap();
    git(&repo, &["mv", "crates", "repos/h/crates"]).await;
    git(&repo, &["commit", "-qm", "move"]).await;
    git(&repo, &["push", "-q", "origin", "HEAD:refs/heads/main"]).await;
    git(&repo, &["checkout", "-q", "work"]).await;
    git(&repo, &["merge", "-q", "mover~1"]).await;
    std::fs::create_dir_all(repo.join("crates/q/src/link")).unwrap();
    std::fs::write(repo.join("crates/q/src/link/pause.rs"), "p\n").unwrap();
    std::fs::write(repo.join("crates/q/src/link.rs"), "a\nmod pause;\n").unwrap();

    git_ship_impl(&repo, request("pause")).await.unwrap();
    assert!(
        repo.join("repos/h/crates/q/src/link/pause.rs").is_file(),
        "followed"
    );
    assert!(
        !repo.join("crates").exists(),
        "nothing left at the old place"
    );
    let link = std::fs::read_to_string(repo.join("repos/h/crates/q/src/link.rs")).unwrap();
    assert!(link.contains("mod pause;"));
}
