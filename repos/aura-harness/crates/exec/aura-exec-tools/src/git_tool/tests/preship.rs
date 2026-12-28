//! `git_ship`'s pre-ship check against a real origin: the target's
//! `preship` runs on the merged branch before the push, a failure pushes
//! nothing, and a branch can't change the check that gates it.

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

/// [`repo_with_bare_origin`] whose `main` on origin names a pre-ship
/// check that fails while `bad.txt` is there and writes the base it was
/// given next to the repo.
async fn repo_with_preship() -> (TempDir, std::path::PathBuf, std::path::PathBuf) {
    let (parent, repo, origin) = repo_with_bare_origin().await;
    let seen = parent.path().join("preship-base");
    std::fs::create_dir_all(repo.join(".aura")).unwrap();
    std::fs::write(
        repo.join(".aura/merge-queue.toml"),
        format!(
            "preship = 'test ! -f bad.txt && echo \"$AURA_QUEUE_BASE\" > \"{}\"'\n",
            seen.display()
        ),
    )
    .unwrap();
    git(&repo, &["add", "-A"]).await;
    git(&repo, &["commit", "-qm", "queue config"]).await;
    git(&repo, &["push", "-q", "origin", "HEAD:refs/heads/main"]).await;
    (parent, repo, origin)
}

async fn origin_has_work(origin: &Path) -> bool {
    let out = Command::new("git")
        .args(["rev-parse", "--verify", "--quiet", "refs/heads/work"])
        .current_dir(origin)
        .output()
        .await
        .unwrap();
    out.status.success()
}

async fn origin_main(origin: &Path) -> String {
    let out = Command::new("git")
        .args(["rev-parse", "refs/heads/main"])
        .current_dir(origin)
        .output()
        .await
        .unwrap();
    String::from_utf8_lossy(&out.stdout).trim().to_string()
}

#[tokio::test]
async fn a_branch_that_fails_the_preship_check_is_not_pushed() {
    if !git_available() {
        return;
    }
    let (_parent, repo, origin) = repo_with_preship().await;
    std::fs::write(repo.join("bad.txt"), "x").unwrap();
    let err = git_ship_impl(&repo, request("bad")).await.unwrap_err();
    assert!(
        matches!(err, GitToolError::PreshipFailed { ref target, .. } if target == "main"),
        "{err:?}"
    );
    assert!(err.to_string().contains("call git_ship again"), "{err}");
    assert!(!origin_has_work(&origin).await, "nothing is pushed");
}

#[tokio::test]
async fn a_branch_that_passes_is_pushed_and_the_check_got_the_target_as_its_base() {
    if !git_available() {
        return;
    }
    let (parent, repo, origin) = repo_with_preship().await;
    std::fs::write(repo.join("good.txt"), "x").unwrap();
    let shipped = git_ship_impl(&repo, request("good")).await.unwrap();
    assert!(origin_has_work(&origin).await);
    let said = shipped.preship.clone().unwrap();
    assert!(said.contains("passed"), "{said}");
    let base = std::fs::read_to_string(parent.path().join("preship-base")).unwrap();
    assert_eq!(base.trim(), origin_main(&origin).await);
    assert!(shipped.to_json()["preship"].is_string());
}

#[tokio::test]
async fn the_check_comes_from_the_target_not_the_branch() {
    if !git_available() {
        return;
    }
    let (_parent, repo, origin) = repo_with_preship().await;
    // The branch turns its own check off; the target's still runs.
    std::fs::write(repo.join(".aura/merge-queue.toml"), "batch = 1\n").unwrap();
    std::fs::write(repo.join("bad.txt"), "x").unwrap();
    let err = git_ship_impl(&repo, request("sneaky")).await.unwrap_err();
    assert!(matches!(err, GitToolError::PreshipFailed { .. }), "{err:?}");
    assert!(!origin_has_work(&origin).await);
}

#[tokio::test]
async fn a_target_without_a_preship_check_ships_as_before() {
    if !git_available() {
        return;
    }
    let (_parent, repo, origin) = repo_with_bare_origin().await;
    git(&repo, &["push", "-q", "origin", "HEAD:refs/heads/main"]).await;
    std::fs::write(repo.join("bad.txt"), "x").unwrap();
    let shipped = git_ship_impl(&repo, request("plain")).await.unwrap();
    assert!(shipped.preship.is_none());
    assert!(origin_has_work(&origin).await);
}

#[tokio::test]
async fn a_preship_check_that_does_not_finish_lets_the_ship_go_on() {
    if !git_available() {
        return;
    }
    let (_parent, repo, _origin) = repo_with_bare_origin().await;
    std::fs::create_dir_all(repo.join(".aura")).unwrap();
    std::fs::write(repo.join(".aura/merge-queue.toml"), "preship = 'sleep 5'\n").unwrap();
    git(&repo, &["add", "-A"]).await;
    git(&repo, &["commit", "-qm", "slow check"]).await;
    git(&repo, &["push", "-q", "origin", "HEAD:refs/heads/main"]).await;
    git(&repo, &["fetch", "-q", "origin", "main"]).await;
    let said = crate::git_tool::preship::check_preship_within(
        &repo,
        "main",
        Duration::from_secs(20),
        Duration::from_millis(1500),
    )
    .await
    .unwrap()
    .unwrap();
    assert!(said.contains("did not finish"), "{said}");
    assert!(said.contains("timed out"), "{said}");
}

/// [`repo_with_bare_origin`] whose `main` on origin names `sleep 30` as
/// its pre-ship check, writing a marker before it sleeps.
async fn repo_with_slow_preship() -> (TempDir, std::path::PathBuf, std::path::PathBuf) {
    let (parent, repo, origin) = repo_with_bare_origin().await;
    let started = parent.path().join("preship-started");
    std::fs::create_dir_all(repo.join(".aura")).unwrap();
    std::fs::write(
        repo.join(".aura/merge-queue.toml"),
        format!("preship = 'touch \"{}\" && sleep 30'\n", started.display()),
    )
    .unwrap();
    git(&repo, &["add", "-A"]).await;
    git(&repo, &["commit", "-qm", "slow check"]).await;
    git(&repo, &["push", "-q", "origin", "HEAD:refs/heads/main"]).await;
    (parent, repo, origin)
}

#[tokio::test]
async fn a_check_longer_than_the_ships_budget_is_cut_off_and_the_ship_still_pushes() {
    if !git_available() {
        return;
    }
    let (parent, repo, origin) = repo_with_slow_preship().await;
    std::fs::write(repo.join("good.txt"), "x").unwrap();
    let mut slow = request("slow");
    slow.push_policy = PushPolicy::single(Duration::from_secs(1));
    let started = std::time::Instant::now();

    let budget = Duration::from_secs(6);
    let shipped = crate::git_tool::ship::git_ship_within(&repo, slow, budget)
        .await
        .unwrap();

    assert!(
        started.elapsed() < Duration::from_secs(20),
        "{:?}",
        started.elapsed()
    );
    assert!(parent.path().join("preship-started").exists());
    let said = shipped.preship.clone().unwrap();
    assert!(said.contains("did not finish within"), "{said}");
    assert!(
        origin_has_work(&origin).await,
        "the ship pushed after the cut-off"
    );
    assert_eq!(shipped.to_json()["queue_status"], "unconfirmed");
    assert!(shipped.to_json()["merge_queue"].is_object());
}

#[tokio::test]
async fn a_ship_with_no_time_left_skips_the_check_and_still_pushes() {
    if !git_available() {
        return;
    }
    let (parent, repo, origin) = repo_with_slow_preship().await;
    std::fs::write(repo.join("good.txt"), "x").unwrap();

    let shipped = crate::git_tool::ship::git_ship_within(&repo, request("late"), Duration::ZERO)
        .await
        .unwrap();

    let said = shipped.preship.clone().unwrap();
    assert!(said.contains("skipped"), "{said}");
    assert!(
        !parent.path().join("preship-started").exists(),
        "never started"
    );
    assert!(origin_has_work(&origin).await);
}

/// A merge runner that answers `said` and notes what it was asked and
/// whether the scratch ref was on origin while it was asked.
struct FakeRunner {
    said: Option<aura_exec_merge_queue::runner::PreshipState>,
    origin: std::path::PathBuf,
    asked: std::sync::Mutex<Vec<(aura_exec_merge_queue::runner::PreshipRequest, bool)>>,
}

impl FakeRunner {
    fn new(said: Option<aura_exec_merge_queue::runner::PreshipState>, origin: &Path) -> Self {
        Self {
            said,
            origin: origin.to_path_buf(),
            asked: std::sync::Mutex::new(Vec::new()),
        }
    }

    fn asked(&self) -> Vec<(aura_exec_merge_queue::runner::PreshipRequest, bool)> {
        self.asked.lock().unwrap().clone()
    }
}

#[async_trait::async_trait]
impl crate::git_tool::PreshipHook for FakeRunner {
    async fn check(
        &self,
        _workspace: &Path,
        request: &aura_exec_merge_queue::runner::PreshipRequest,
        _limit: Duration,
    ) -> aura_exec_merge_queue::runner::PreshipAsk {
        let pushed = Command::new("git")
            .args(["rev-parse", "--verify", "--quiet", &request.reference])
            .current_dir(&self.origin)
            .output()
            .await
            .unwrap();
        let pushed = String::from_utf8_lossy(&pushed.stdout).trim() == request.head;
        self.asked.lock().unwrap().push((request.clone(), pushed));
        match &self.said {
            Some(state) => aura_exec_merge_queue::runner::PreshipAsk::Done(state.clone()),
            None => aura_exec_merge_queue::runner::PreshipAsk::Unavailable(
                "the merge runner is not running".into(),
            ),
        }
    }
}

async fn origin_has(origin: &Path, reference: &str) -> bool {
    Command::new("git")
        .args(["rev-parse", "--verify", "--quiet", reference])
        .current_dir(origin)
        .output()
        .await
        .unwrap()
        .status
        .success()
}

#[tokio::test]
async fn a_runner_that_passes_the_check_ships_without_running_it_here() {
    use aura_exec_merge_queue::runner::PreshipState;
    if !git_available() {
        return;
    }
    let (parent, repo, origin) = repo_with_preship().await;
    // The local check would fail; the runner's verdict is the one that counts.
    std::fs::write(repo.join("bad.txt"), "x").unwrap();
    let runner = FakeRunner::new(
        Some(PreshipState::Passed {
            command: "cargo test".into(),
            secs: 3,
        }),
        &origin,
    );

    let shipped = crate::git_tool::git_ship_with(&repo, request("remote"), Some(&runner))
        .await
        .unwrap();

    let said = shipped.preship.clone().unwrap();
    assert!(said.contains("passed on the merge runner"), "{said}");
    assert!(origin_has_work(&origin).await);
    assert!(
        !parent.path().join("preship-base").exists(),
        "nothing ran here"
    );
    let asked = runner.asked();
    assert_eq!(asked.len(), 1);
    let (request, pushed) = &asked[0];
    assert!(
        pushed,
        "the merged head was on origin while the runner checked it"
    );
    assert_eq!(request.branch, "work");
    assert_eq!(request.reference, "refs/aura-preship/work");
    assert_eq!(request.base, origin_main(&origin).await);
    assert!(request.limit_secs.is_some());
    assert!(
        !origin_has(&origin, "refs/aura-preship/work").await,
        "the scratch ref is gone after the ship"
    );
}

#[tokio::test]
async fn a_runner_that_fails_the_check_pushes_nothing() {
    use aura_exec_merge_queue::runner::PreshipState;
    if !git_available() {
        return;
    }
    let (_parent, repo, origin) = repo_with_preship().await;
    std::fs::write(repo.join("good.txt"), "x").unwrap();
    let runner = FakeRunner::new(
        Some(PreshipState::Failed {
            command: "cargo test".into(),
            output: "test it_works ... FAILED".into(),
            secs: 4,
        }),
        &origin,
    );

    let err = crate::git_tool::git_ship_with(&repo, request("remote"), Some(&runner))
        .await
        .unwrap_err();

    assert!(
        matches!(err, GitToolError::PreshipFailed { ref output, .. } if output.contains("FAILED")),
        "{err:?}"
    );
    assert!(!origin_has_work(&origin).await, "nothing is pushed");
    assert!(!origin_has(&origin, "refs/aura-preship/work").await);
}

#[tokio::test]
async fn an_unavailable_runner_falls_back_to_checking_here() {
    if !git_available() {
        return;
    }
    let (parent, repo, origin) = repo_with_preship().await;
    std::fs::write(repo.join("good.txt"), "x").unwrap();
    let runner = FakeRunner::new(None, &origin);

    let shipped = crate::git_tool::git_ship_with(&repo, request("fallback"), Some(&runner))
        .await
        .unwrap();

    let said = shipped.preship.clone().unwrap();
    assert!(said.contains("passed"), "{said}");
    assert!(
        said.contains("checked on this computer: the merge runner is not running"),
        "{said}"
    );
    assert!(parent.path().join("preship-base").exists(), "it ran here");
    assert_eq!(runner.asked().len(), 1);
    assert!(origin_has_work(&origin).await);
    assert!(!origin_has(&origin, "refs/aura-preship/work").await);
}

#[test]
fn the_push_keeps_its_attempts_back_up_to_two_minutes() {
    use crate::git_tool::ship::push_reserve;
    let quick = PushPolicy {
        per_attempt_timeout: Duration::from_secs(10),
        attempts: 2,
    };
    assert_eq!(push_reserve(quick), Duration::from_secs(20));
    let none = PushPolicy {
        attempts: 0,
        ..quick
    };
    assert_eq!(push_reserve(none), Duration::from_secs(10));
    let slow = PushPolicy::single(Duration::from_secs(600));
    assert_eq!(push_reserve(slow), Duration::from_secs(120));
    assert!(crate::git_tool::SHIP_BUDGET > push_reserve(slow));
}
