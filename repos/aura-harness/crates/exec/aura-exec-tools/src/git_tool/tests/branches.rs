//! One branch per task: `git_start_task`, the pin that lets a machine
//! push only its own agent's branches, and follow-up work after a merge
//! moving to a new branch.

use super::*;
use crate::git_tool::{git_ship_impl, start_task_branch, ShipRequest};

const PIN: &str = "aura/first-task-rus207";

/// A repo whose origin has `main`, checked out on `main`.
async fn on_main() -> (TempDir, std::path::PathBuf, std::path::PathBuf) {
    let (parent, repo, origin) = repo_with_bare_origin().await;
    git(&repo, &["push", "-q", "origin", "HEAD:refs/heads/main"]).await;
    git(&repo, &["checkout", "-q", "-B", "main", "origin/main"]).await;
    (parent, repo, origin)
}

fn pinned_ship(message: &str) -> ShipRequest<'_> {
    ShipRequest {
        message,
        target: "main",
        push: PushTarget {
            only_branch: Some(PIN),
            ..PushTarget::default()
        },
        timeout: Duration::from_secs(20),
        push_policy: PushPolicy::single(Duration::from_secs(20)),
        task: None,
        credit: None,
    }
}

async fn on_origin(origin: &Path, branch: &str) -> bool {
    let out = tokio::process::Command::new("git")
        .args(["rev-parse", "--verify", "--quiet"])
        .arg(format!("refs/heads/{branch}"))
        .current_dir(origin)
        .output()
        .await
        .unwrap();
    out.status.success()
}

#[tokio::test]
async fn two_tasks_from_one_agent_ship_on_separate_fresh_branches() {
    if !git_available() {
        return;
    }
    let (_parent, repo, origin) = on_main().await;
    let timeout = Duration::from_secs(20);
    let first = start_task_branch(&repo, PIN, "main", timeout)
        .await
        .unwrap();
    assert_eq!(first.branch, PIN);
    assert_eq!(first.from, "origin/main");
    std::fs::write(repo.join("one.txt"), "1").unwrap();
    git_ship_impl(&repo, pinned_ship("task one")).await.unwrap();

    let second = start_task_branch(&repo, "aura/second-task-rus207", "main", timeout)
        .await
        .unwrap();
    assert_eq!(second.branch, "aura/second-task-rus207");
    assert!(
        !repo.join("one.txt").exists(),
        "the second starts from main, not the first"
    );
    std::fs::write(repo.join("two.txt"), "2").unwrap();
    let shipped = git_ship_impl(&repo, pinned_ship("task two")).await.unwrap();

    assert_eq!(shipped.branch, "aura/second-task-rus207");
    assert!(on_origin(&origin, PIN).await && on_origin(&origin, &shipped.branch).await);
    let files = git(
        &origin,
        &[
            "ls-tree",
            "--name-only",
            "refs/heads/aura/second-task-rus207",
        ],
    )
    .await;
    assert!(
        files.contains("two.txt") && !files.contains("one.txt"),
        "{files}"
    );
}

#[tokio::test]
async fn a_taken_name_is_never_reused() {
    if !git_available() {
        return;
    }
    let (_parent, repo, _origin) = on_main().await;
    let timeout = Duration::from_secs(20);
    start_task_branch(&repo, PIN, "main", timeout)
        .await
        .unwrap();
    std::fs::write(repo.join("one.txt"), "1").unwrap();
    git_ship_impl(&repo, pinned_ship("task one")).await.unwrap();
    let again = start_task_branch(&repo, PIN, "main", timeout)
        .await
        .unwrap();
    assert_eq!(again.branch, "aura/first-task-2-rus207");
}

#[tokio::test]
async fn a_pinned_machine_is_refused_another_agents_branch_and_main() {
    if !git_available() {
        return;
    }
    let (_parent, repo, origin) = on_main().await;
    for refused in ["aura/their-work-rus204", "main", "feature/x-rus207"] {
        git(&repo, &["checkout", "-q", "-B", refused, "origin/main"]).await;
        std::fs::write(repo.join("x.txt"), refused).unwrap();
        let shipped = git_ship_impl(&repo, pinned_ship("not mine")).await;
        assert!(
            matches!(
                shipped,
                Err(GitToolError::BranchNotAllowed { .. } | GitToolError::ProtectedBranch { .. })
            ),
            "{refused}: {shipped:?}"
        );
        if refused != "main" {
            assert!(
                !on_origin(&origin, refused).await,
                "{refused} never reached origin"
            );
        }
        git(&repo, &["checkout", "-q", "--", "."]).await;
        let _ = std::fs::remove_file(repo.join("x.txt"));
    }
}

#[tokio::test]
async fn starting_a_task_refuses_to_leave_work_behind() {
    if !git_available() {
        return;
    }
    let (_parent, repo, _origin) = on_main().await;
    let timeout = Duration::from_secs(20);
    start_task_branch(&repo, PIN, "main", timeout)
        .await
        .unwrap();
    std::fs::write(repo.join("draft.txt"), "wip").unwrap();
    let dirty = start_task_branch(&repo, "aura/next-rus207", "main", timeout).await;
    assert!(
        matches!(&dirty, Err(GitToolError::WorkLeftBehind(why)) if why.contains("draft.txt")),
        "{dirty:?}"
    );
    git(&repo, &["add", "-A"]).await;
    git(&repo, &["commit", "-qm", "local only"]).await;
    let unpushed = start_task_branch(&repo, "aura/next-rus207", "main", timeout).await;
    assert!(
        matches!(&unpushed, Err(GitToolError::WorkLeftBehind(why)) if why.contains("local only")),
        "{unpushed:?}"
    );
}

#[tokio::test]
async fn follow_up_work_after_a_merge_ships_on_a_new_branch() {
    if !git_available() {
        return;
    }
    let (_parent, repo, origin) = on_main().await;
    let timeout = Duration::from_secs(20);
    start_task_branch(&repo, PIN, "main", timeout)
        .await
        .unwrap();
    std::fs::write(repo.join("one.txt"), "1").unwrap();
    let shipped = git_ship_impl(&repo, pinned_ship("task one")).await.unwrap();
    // The queue merged it and deleted the branch.
    git(&origin, &["update-ref", "refs/heads/main", &shipped.head]).await;
    git(&origin, &["update-ref", "-d", &format!("refs/heads/{PIN}")]).await;

    std::fs::write(repo.join("more.txt"), "more").unwrap();
    let request = ShipRequest {
        task: Some("polish the first task"),
        ..pinned_ship("more work")
    };
    let follow_up = git_ship_impl(&repo, request).await.unwrap();

    assert_eq!(follow_up.branch, "aura/polish-the-first-task-rus207");
    assert!(
        !on_origin(&origin, PIN).await,
        "the merged branch is not pushed again"
    );
    assert!(on_origin(&origin, &follow_up.branch).await);
}

#[tokio::test]
async fn a_commit_list_that_cant_be_read_refuses_to_start() {
    if !git_available() {
        return;
    }
    let (_parent, repo, _origin) = on_main().await;
    // An unborn branch: `rev-list HEAD` fails.
    git(&repo, &["checkout", "-q", "--orphan", "empty"]).await;
    git(&repo, &["rm", "-rqf", "."]).await;
    let started =
        start_task_branch(&repo, "aura/next-rus207", "main", Duration::from_secs(20)).await;
    assert!(
        matches!(&started, Err(GitToolError::WorkLeftBehind(why)) if why.contains("could not tell")),
        "{started:?}"
    );
}

#[tokio::test]
async fn a_follow_up_name_the_pin_refuses_is_never_checked_out() {
    if !git_available() {
        return;
    }
    let (_parent, repo, origin) = on_main().await;
    let timeout = Duration::from_secs(20);
    start_task_branch(&repo, PIN, "main", timeout)
        .await
        .unwrap();
    std::fs::write(repo.join("one.txt"), "1").unwrap();
    let shipped = git_ship_impl(&repo, pinned_ship("task one")).await.unwrap();
    git(&origin, &["update-ref", "refs/heads/main", &shipped.head]).await;
    std::fs::write(repo.join("more.txt"), "more").unwrap();
    git(&repo, &["add", "-A"]).await;
    git(&repo, &["commit", "-qm", "more"]).await;
    let refuse = |name: &str| {
        Err(GitToolError::BranchNotAllowed {
            branch: name.to_string(),
            allowed: PIN.to_string(),
        })
    };
    let moved = crate::git_tool::branches::follow_up_branch(
        &repo,
        PIN,
        "main",
        Some("polish"),
        refuse,
        timeout,
    )
    .await;
    assert!(
        matches!(moved, Err(GitToolError::BranchNotAllowed { .. })),
        "{moved:?}"
    );
    let current = git(&repo, &["rev-parse", "--abbrev-ref", "HEAD"]).await;
    assert_eq!(current, PIN, "still on its branch");
    let branches = git(&repo, &["branch", "--list", "aura/polish*"]).await;
    assert!(branches.is_empty(), "no branch made: {branches}");
}

#[tokio::test]
async fn a_plan_in_the_worktree_never_blocks_a_new_task() {
    if !git_available() {
        return;
    }
    let (_parent, repo, _origin) = on_main().await;
    std::fs::create_dir_all(repo.join(".aura/plans")).unwrap();
    std::fs::write(repo.join(".aura/plans/old.plan.md"), "notes").unwrap();
    let started =
        start_task_branch(&repo, "aura/next-rus207", "main", Duration::from_secs(20)).await;
    assert!(started.is_ok(), "{started:?}");
    assert!(repo.join(".aura/plans/old.plan.md").exists(), "kept");
}

fn write_fixture(repo: &Path, path: &str, contents: &str) {
    let file = repo.join(path);
    std::fs::create_dir_all(file.parent().unwrap()).unwrap();
    std::fs::write(file, contents).unwrap();
}

#[tokio::test]
async fn untracked_task_json_at_any_depth_permits_start() {
    if !git_available() {
        return;
    }
    let (_parent, repo, _origin) = on_main().await;
    let tasks = [
        (".aura/tasks/first.json", r#"{"task":1}"#),
        ("packages/member/.aura/tasks/second.json", r#"{"task":2}"#),
    ];
    for (path, contents) in tasks {
        write_fixture(&repo, path, contents);
    }
    start_task_branch(&repo, PIN, "main", Duration::from_secs(20))
        .await
        .unwrap();
    assert_eq!(git(&repo, &["branch", "--show-current"]).await, PIN);
    for (path, contents) in tasks {
        assert_eq!(std::fs::read_to_string(repo.join(path)).unwrap(), contents);
        assert_eq!(
            git(&repo, &["ls-files", "--others", "--", path]).await,
            path
        );
    }
}

#[tokio::test]
async fn untracked_task_json_does_not_hide_user_work() {
    if !git_available() {
        return;
    }
    let task = ".aura/tasks/current.json";
    let contents = r#"{"state":"active"}"#;
    for user_path in [
        "draft.txt",
        ".aura/tasks/notes.md",
        ".aura/settings.json",
        ".aura/tasks/tracked.json",
    ] {
        let (_parent, repo, _origin) = on_main().await;
        if user_path == ".aura/tasks/tracked.json" {
            write_fixture(&repo, user_path, "{}");
            git(&repo, &["add", user_path]).await;
            git(&repo, &["commit", "-qm", "track task record"]).await;
            git(&repo, &["push", "-q", "origin", "main"]).await;
        }
        write_fixture(&repo, task, contents);
        write_fixture(&repo, user_path, "user edit");
        let started = start_task_branch(&repo, PIN, "main", Duration::from_secs(20)).await;
        assert!(
            matches!(&started, Err(GitToolError::WorkLeftBehind(_))),
            "{user_path}: {started:?}"
        );
        assert_eq!(git(&repo, &["branch", "--show-current"]).await, "main");
        assert_eq!(std::fs::read_to_string(repo.join(task)).unwrap(), contents);
        assert_eq!(
            std::fs::read_to_string(repo.join(user_path)).unwrap(),
            "user edit"
        );
    }
}

#[tokio::test]
async fn a_task_in_a_repo_with_no_commit_starts_at_the_start_commit() {
    if !git_available() {
        return;
    }
    let (_parent, repo, _origin) = empty_origin_clone().await;
    let started = start_task_branch(&repo, PIN, "main", Duration::from_secs(20))
        .await
        .unwrap();
    assert_eq!(started.branch, PIN);
    assert_eq!(started.from, "the start commit (origin has no main yet)");
    let elsewhere = TempDir::new().unwrap();
    init_repo(elsewhere.path()).await;
    let shared = aura_exec_merge_queue::start_commit::start_commit(elsewhere.path())
        .await
        .unwrap();
    assert_eq!(started.base, shared, "every member shares one root");
    assert_eq!(git(&repo, &["rev-parse", "HEAD"]).await, shared);
    assert_eq!(git(&repo, &["log", "--format=%s"]).await, "Start");
    let parents = git(&repo, &["rev-list", "--parents", "-n1", "HEAD"]).await;
    assert_eq!(parents, shared, "a root: no parent");
    let current = git(&repo, &["rev-parse", "--abbrev-ref", "HEAD"]).await;
    assert_eq!(current, PIN);
}

#[tokio::test]
async fn a_task_on_commits_an_empty_origin_lacks_starts_at_head() {
    if !git_available() {
        return;
    }
    let (_parent, repo, _origin) = repo_with_bare_origin().await;
    git(&repo, &["checkout", "-q", "-b", "main"]).await;
    let head = git(&repo, &["rev-parse", "HEAD"]).await;
    let started = start_task_branch(&repo, PIN, "main", Duration::from_secs(20))
        .await
        .unwrap();
    assert_eq!(started.branch, PIN);
    assert_eq!(started.base, head, "the unpushed commit comes along");
    assert_eq!(started.from, "HEAD (origin has no main yet)");
    assert!(repo.join("a.txt").exists());
}

#[tokio::test]
async fn a_task_on_a_machine_seeded_without_origin_starts_at_what_the_hub_seeded() {
    if !git_available() {
        return;
    }
    // A managed machine's workspace: no remote and no branch but the
    // agent's, at the commit the hub's bundle held.
    let dir = TempDir::new().unwrap();
    let repo = dir.path();
    init_repo(repo).await;
    git(repo, &["checkout", "-q", "-b", PIN]).await;
    std::fs::write(repo.join("a.txt"), b"a").unwrap();
    git_commit_impl(repo, "seeded", Duration::from_secs(10))
        .await
        .unwrap();
    let seed = git(repo, &["rev-parse", "HEAD"]).await;
    git(repo, &["update-ref", "refs/aura/hub-head", &seed]).await;
    std::fs::write(repo.join("one.txt"), b"1").unwrap();
    git_commit_impl(repo, "task one", Duration::from_secs(10))
        .await
        .unwrap();
    let branches = git(repo, &["for-each-ref", "--format=%(refname)", "refs/heads"]).await;
    assert_eq!(branches, format!("refs/heads/{PIN}"), "no local main");

    let timeout = Duration::from_secs(20);
    let second = start_task_branch(repo, "aura/second-task-rus207", "main", timeout)
        .await
        .expect("a task starts without origin or a local target");
    assert_eq!(second.branch, "aura/second-task-rus207");
    assert_eq!(second.base, seed, "not on top of the first task's commit");
    assert!(second.from.contains("the hub seeded"), "{}", second.from);
    assert_eq!(
        git(repo, &["rev-parse", "--abbrev-ref", "HEAD"]).await,
        "aura/second-task-rus207"
    );

    // A local target, where there is one, still wins.
    git(repo, &["branch", "main", PIN]).await;
    let third = start_task_branch(repo, "aura/third-task-rus207", "main", timeout)
        .await
        .unwrap();
    assert_eq!(third.from, "main");
    assert_eq!(third.base, git(repo, &["rev-parse", "main"]).await);
}
