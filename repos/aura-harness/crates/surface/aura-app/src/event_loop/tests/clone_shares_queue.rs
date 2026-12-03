//! A push from a separate clone of a channel project's GitHub repo goes
//! to the project's merge queue, so the repo never gets a second queue
//! (and a second cloud runner revoking the first one's token).

use super::*;
use crate::event_loop::factory::repos::project_clone_of;
use aura_exec_merge_queue::RepoPaths;
use std::path::Path;

const ORIGIN: &str = "https://github.com/o/r.git";

fn git(dir: &Path, args: &[&str]) {
    let out = std::process::Command::new("git")
        .args(args)
        .current_dir(dir)
        .env("GIT_AUTHOR_NAME", "t")
        .env("GIT_AUTHOR_EMAIL", "t@t")
        .env("GIT_COMMITTER_NAME", "t")
        .env("GIT_COMMITTER_EMAIL", "t@t")
        .output()
        .unwrap();
    assert!(out.status.success(), "git {args:?}: {out:?}");
}

/// A repo on main whose `origin` is `origin`.
fn repo_on(dir: &Path, origin: &str) {
    git(dir, &["init", "-q", "-b", "main"]);
    std::fs::write(dir.join("README"), "x").unwrap();
    git(dir, &["add", "-A"]);
    git(dir, &["commit", "-qm", "seed"]);
    git(dir, &["remote", "add", "origin", origin]);
}

/// A clone of `from` with its own `.git`, its `origin` set to `origin`.
fn clone_of(from: &Path, into: &Path, origin: &str) {
    let (from, into) = (from.to_str().unwrap(), into.to_str().unwrap());
    git(Path::new("/"), &["clone", "-q", from, into]);
    git(Path::new(into), &["remote", "set-url", "origin", origin]);
}

#[tokio::test]
async fn a_separate_clone_of_a_projects_github_repo_uses_the_projects_queue() {
    let (fixture, _commands) = fixture();
    let mut b = borrowed(&fixture);
    let links = b.links.clone();
    let mut state = loop_state(&fixture, &mut b);
    let project = TempDir::new().unwrap();
    repo_on(project.path(), ORIGIN);
    let (project_id, _) = super::support::open_project(&fixture.hub, project.path());
    let create = UiEvent::CreateChannel {
        slug: "clones".to_string(),
        title: "Clones".to_string(),
        description: String::new(),
        project_id: Some(project_id),
        placement: aura_ui::host::PlacementView::Local,
    };
    handle_ui_event(&mut state, create, &links).await;

    let (same, other) = (TempDir::new().unwrap(), TempDir::new().unwrap());
    let (same, other) = (same.path().join("w"), other.path().join("w"));
    clone_of(project.path(), &same, ORIGIN);
    clone_of(project.path(), &other, "https://github.com/o/elsewhere.git");
    let project_repo = RepoPaths::of(project.path()).await.unwrap();
    let same_repo = RepoPaths::of(&same).await.unwrap();
    assert_ne!(
        same_repo.common, project_repo.common,
        "a clone has its own .git"
    );

    let found = project_clone_of(&fixture.hub, &same_repo).await;
    assert_eq!(
        found.map(|repo| repo.common),
        Some(project_repo.common.clone())
    );
    assert!(
        project_clone_of(&fixture.hub, &project_repo)
            .await
            .is_none(),
        "the project's own repo keeps its queue"
    );
    let other_repo = RepoPaths::of(&other).await.unwrap();
    assert!(
        project_clone_of(&fixture.hub, &other_repo).await.is_none(),
        "a clone pointed at another GitHub repo gets a queue of its own"
    );
}
