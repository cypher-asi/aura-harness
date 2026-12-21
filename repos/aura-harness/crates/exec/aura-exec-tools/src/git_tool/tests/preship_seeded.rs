//! `git_ship` in a workspace its hub seeded, which has no `origin`: the
//! pre-ship check the seeded commit names runs before the hub is asked
//! to publish, a failing check publishes nothing, and one that can't run
//! or finish ships and says so.

use super::*;
use crate::git_tool::ship::git_ship_hooked;
use crate::git_tool::ship::SHIP_BUDGET;
use crate::git_tool::{git_ship_through, ShipHooks, ShipRelay, ShipRequest};
use std::sync::Mutex;

const BRANCH: &str = "aura/fix-rus1";

/// A hub that publishes every branch it is asked for, keeping the asks.
#[derive(Default)]
struct Hub {
    asked: Mutex<Vec<String>>,
}

#[async_trait::async_trait]
impl ShipRelay for Hub {
    async fn publish(&self, _branch: &str, head: &str) -> Result<Option<String>, String> {
        self.asked.lock().unwrap().push(head.to_string());
        Ok(Some("origin".to_string()))
    }
}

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

/// A workspace as a managed machine has it: no remote, on the agent's
/// branch at the commit the hub seeded, which names `preship` as its
/// pre-ship check, with a change not yet committed. Returns the
/// workspace and the seeded commit.
async fn seeded_with(preship: &str) -> (TempDir, String) {
    let dir = TempDir::new().unwrap();
    init_repo(dir.path()).await;
    git(dir.path(), &["checkout", "-q", "-b", BRANCH]).await;
    std::fs::create_dir_all(dir.path().join(".aura")).unwrap();
    let config = format!("preship = '{preship}'\n");
    std::fs::write(dir.path().join(".aura/merge-queue.toml"), config).unwrap();
    git_commit_impl(dir.path(), "seed", Duration::from_secs(10))
        .await
        .unwrap();
    let seed = git(dir.path(), &["rev-parse", "HEAD"]).await;
    git(dir.path(), &["update-ref", "refs/aura/hub-head", &seed]).await;
    std::fs::write(dir.path().join("fix.txt"), b"f").unwrap();
    (dir, seed)
}

async fn ship(
    dir: &Path,
    hub: &Hub,
    budget: Duration,
) -> Result<crate::git_tool::Shipped, GitToolError> {
    let hooks = ShipHooks {
        preship: None,
        relay: Some(hub),
    };
    if budget == SHIP_BUDGET {
        return git_ship_through(dir, request("the fix"), hooks).await;
    }
    git_ship_hooked(dir, request("the fix"), budget, hooks).await
}

#[tokio::test]
async fn a_seeded_workspace_runs_the_seeded_commits_check_and_says_it_passed() {
    if !git_available() {
        return;
    }
    let seen = TempDir::new().unwrap();
    let base = seen.path().join("base");
    let check = format!(
        "test ! -f bad.txt && echo \"$AURA_QUEUE_BASE\" > \"{}\"",
        base.display()
    );
    let (dir, seed) = seeded_with(&check).await;
    let hub = Hub::default();
    let shipped = ship(dir.path(), &hub, SHIP_BUDGET).await.expect("shipped");
    let said = shipped.preship.clone().expect("the check is named");
    assert!(said.contains("passed in"), "{said}");
    assert!(
        said.contains(&format!("seeded at ({})", &seed[..7])),
        "{said}"
    );
    assert_eq!(std::fs::read_to_string(&base).unwrap().trim(), seed);
    assert_eq!(
        *hub.asked.lock().unwrap(),
        std::slice::from_ref(&shipped.head)
    );
    assert!(shipped.to_json()["preship"].is_string());
}

#[tokio::test]
async fn each_seeded_check_gets_a_fresh_directory_removed_even_on_failure() {
    use crate::git_tool::preship::check_preship_seeded;

    if !git_available() {
        return;
    }
    let check = r#"d="$AURA_SEEDED_CHECK_DIR" && test -d "$d" && test -z "$(ls -A "$d")" && touch "$d/marker" && echo "$d" > seen && test ! -f fail"#;
    let (dir, _) = seeded_with(check).await;
    let workspace = dir.path();
    let timeout = Duration::from_secs(20);
    let mut previous = None;
    for fail in [false, true] {
        if fail {
            std::fs::write(workspace.join("fail"), b"").unwrap();
        }
        let result = check_preship_seeded(workspace, timeout, SHIP_BUDGET).await;
        if fail {
            assert!(matches!(result, Err(GitToolError::PreshipFailed { .. })));
        } else {
            assert!(result.unwrap().unwrap().contains("passed in"));
        }
        let seen = std::fs::read_to_string(workspace.join("seen")).unwrap();
        let path = Path::new(seen.trim_end());
        assert!(path.is_absolute());
        assert!(!path.try_exists().unwrap());
        assert_ne!(previous.as_deref(), Some(path));
        previous = Some(path.to_owned());
    }
}

#[tokio::test]
async fn a_failing_check_stops_the_ship_before_the_hub_is_asked() {
    if !git_available() {
        return;
    }
    let (dir, seed) = seeded_with("echo checking; test ! -f bad.txt").await;
    std::fs::write(dir.path().join("bad.txt"), b"b").unwrap();
    // The branch can't turn the check off: the seeded commit names it.
    std::fs::write(
        dir.path().join(".aura/merge-queue.toml"),
        "preship = 'true'\n",
    )
    .unwrap();
    let hub = Hub::default();
    let err = ship(dir.path(), &hub, SHIP_BUDGET)
        .await
        .expect_err("stopped");
    assert!(matches!(err, GitToolError::PreshipFailed { .. }), "{err}");
    let said = err.to_string();
    assert!(said.contains("not pushed"), "{said}");
    assert!(said.contains("seeded at"), "{said}");
    assert!(said.contains("checking"), "{said}");
    assert!(
        hub.asked.lock().unwrap().is_empty(),
        "nothing was published"
    );
    let head = git(dir.path(), &["rev-parse", "HEAD"]).await;
    assert_ne!(head, seed, "the commit stays on the branch");
}

#[tokio::test]
async fn a_check_the_machine_cannot_run_ships_and_says_so() {
    if !git_available() {
        return;
    }
    let (dir, _seed) = seeded_with("no-such-build-tool-here check").await;
    let hub = Hub::default();
    let shipped = ship(dir.path(), &hub, SHIP_BUDGET).await.expect("shipped");
    let said = shipped.preship.clone().expect("the check is named");
    assert!(
        said.contains("could not run on this machine (exit 127"),
        "{said}"
    );
    assert!(
        said.ends_with("shipped anyway, the merge queue checks it"),
        "{said}"
    );
    assert_eq!(hub.asked.lock().unwrap().len(), 1);
}

#[tokio::test]
async fn a_check_that_runs_out_of_time_ships_and_says_so() {
    if !git_available() {
        return;
    }
    let (dir, _seed) = seeded_with("echo building; sleep 30").await;
    let hub = Hub::default();
    // Three seconds are left after the time kept back for the hub's push.
    let budget = Duration::from_secs(123);
    let shipped = ship(dir.path(), &hub, budget).await.expect("shipped");
    let said = shipped.preship.clone().expect("the check is named");
    assert!(said.contains("did not finish within"), "{said}");
    assert!(said.contains("on this machine"), "{said}");
    assert!(
        said.ends_with("shipped anyway, the merge queue checks it"),
        "{said}"
    );
    assert_eq!(hub.asked.lock().unwrap().len(), 1);

    // With nothing left it is not started.
    std::fs::write(dir.path().join("more.txt"), b"m").unwrap();
    let late = ship(dir.path(), &hub, Duration::from_secs(60)).await;
    let said = late.expect("shipped").preship.expect("the check is named");
    assert!(said.contains("skipped"), "{said}");
}

#[tokio::test]
async fn a_workspace_no_hub_seeded_and_a_seed_without_a_check_run_nothing() {
    if !git_available() {
        return;
    }
    let (plain, _seed) = seeded_with("exit 1").await;
    git(plain.path(), &["update-ref", "-d", "refs/aura/hub-head"]).await;
    let hub = Hub::default();
    let shipped = ship(plain.path(), &hub, SHIP_BUDGET)
        .await
        .expect("shipped");
    assert_eq!(shipped.preship, None);

    let (unchecked, _seed) = seeded_with("exit 1").await;
    let config = unchecked.path().join(".aura/merge-queue.toml");
    std::fs::write(&config, "target = 'main'\n").unwrap();
    git_commit_impl(unchecked.path(), "no check", Duration::from_secs(10))
        .await
        .unwrap();
    git(
        unchecked.path(),
        &["update-ref", "refs/aura/hub-head", "HEAD"],
    )
    .await;
    std::fs::write(unchecked.path().join("more.txt"), b"m").unwrap();
    let shipped = ship(unchecked.path(), &hub, SHIP_BUDGET).await;
    assert_eq!(shipped.expect("shipped").preship, None);
}
