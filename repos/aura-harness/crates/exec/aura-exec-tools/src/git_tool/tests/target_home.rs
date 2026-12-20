//! The merge queue's target in a workspace its hub seeded: `git_ship`
//! merges the newest target the hub sends before it ships,
//! `git_start_task` starts from it, and a published branch is noted.

use super::*;
use crate::git_tool::{git_ship_through, GitStartTaskTool, ShipHooks, ShipRelay, ShipRequest};
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

const BRANCH: &str = "aura/fix-rus1";
const SENT: &str = "refs/aura/target/main";

/// A hub whose project's `origin` is the repo at `upstream`. Asked for
/// the target, it sends `upstream`'s `main` to the workspace the way
/// the node keeps it, or says `refusal`.
struct Hub {
    upstream: PathBuf,
    workspace: PathBuf,
    refusal: Option<String>,
    had: Mutex<Vec<String>>,
    published: Mutex<Vec<String>>,
}

fn git_now(dir: &Path, args: &[&str]) -> String {
    let out = std::process::Command::new("git")
        .args(args)
        .current_dir(dir)
        .output()
        .expect("git");
    assert!(out.status.success(), "git {args:?} failed: {out:?}");
    String::from_utf8_lossy(&out.stdout).trim().to_string()
}

#[async_trait::async_trait]
impl ShipRelay for Hub {
    async fn publish(&self, _branch: &str, head: &str) -> Result<Option<String>, String> {
        self.published.lock().unwrap().push(head.to_string());
        Ok(Some("origin".to_string()))
    }

    async fn latest_target(&self, target: &str, have: &str) -> Result<Option<String>, String> {
        self.had.lock().unwrap().push(have.to_string());
        if let Some(why) = &self.refusal {
            return Err(why.clone());
        }
        let from = self.upstream.display().to_string();
        let spec = format!("+refs/heads/{target}:refs/aura/target/{target}");
        git_now(&self.workspace, &["fetch", "-q", "--no-tags", &from, &spec]);
        Ok(Some(git_now(&self.upstream, &["rev-parse", target])))
    }
}

/// The project's `origin` on `main`, and a workspace seeded from it the
/// way a managed machine's is: no remote, no local `main`, the agent's
/// branch at the seeded commit.
struct Seeded {
    _dir: TempDir,
    upstream: PathBuf,
    workspace: PathBuf,
    seed: String,
}

impl Seeded {
    async fn new() -> Self {
        let dir = TempDir::new().unwrap();
        let upstream = dir.path().join("upstream");
        std::fs::create_dir(&upstream).unwrap();
        init_repo(&upstream).await;
        git(&upstream, &["checkout", "-q", "-B", "main"]).await;
        Self::commit(&upstream, "a.txt", "a").await;
        let workspace = dir.path().join("workspace");
        let from = upstream.display().to_string();
        git(dir.path(), &["clone", "-q", &from, "workspace"]).await;
        for (key, value) in [("user.email", "a@example.com"), ("user.name", "Agent")] {
            git(&workspace, &["config", key, value]).await;
        }
        git(&workspace, &["remote", "remove", "origin"]).await;
        git(&workspace, &["update-ref", "refs/aura/hub-head", "HEAD"]).await;
        git(&workspace, &["checkout", "-q", "-b", BRANCH]).await;
        git(&workspace, &["branch", "-q", "-D", "main"]).await;
        let seed = git(&workspace, &["rev-parse", "HEAD"]).await;
        Self {
            _dir: dir,
            upstream,
            workspace,
            seed,
        }
    }

    /// Commit `text` as `file` in `repo`; the commit.
    async fn commit(repo: &Path, file: &str, text: &str) -> String {
        std::fs::write(repo.join(file), text).unwrap();
        git(repo, &["add", "-A"]).await;
        git(repo, &["commit", "-qm", file]).await;
        git(repo, &["rev-parse", "HEAD"]).await
    }

    fn hub(&self, refusal: Option<&str>) -> Arc<Hub> {
        Arc::new(Hub {
            upstream: self.upstream.clone(),
            workspace: self.workspace.clone(),
            refusal: refusal.map(str::to_string),
            had: Mutex::default(),
            published: Mutex::default(),
        })
    }

    async fn ship(&self, hub: &Hub) -> Result<crate::git_tool::Shipped, GitToolError> {
        let request = ShipRequest {
            message: "the fix",
            target: "main",
            push: PushTarget::default(),
            timeout: Duration::from_secs(20),
            push_policy: PushPolicy::single(Duration::from_secs(20)),
            task: None,
            credit: None,
        };
        let hooks = ShipHooks {
            preship: None,
            relay: Some(hub),
        };
        git_ship_through(&self.workspace, request, hooks).await
    }
}

#[tokio::test]
async fn a_ship_merges_the_newer_target_its_hub_sends_and_notes_what_was_published() {
    if !git_available() {
        return;
    }
    let at = Seeded::new().await;
    let newer = Seeded::commit(&at.upstream, "landed.txt", "someone else's").await;
    std::fs::write(at.workspace.join("fix.txt"), b"f").unwrap();
    let hub = at.hub(None);

    let shipped = at.ship(&hub).await.expect("shipped");
    assert_eq!(
        shipped.pulled,
        format!("merged main as the hub sent it ({})", &newer[..7])
    );
    assert_eq!(*hub.had.lock().unwrap(), std::slice::from_ref(&at.seed));
    git(
        &at.workspace,
        &["merge-base", "--is-ancestor", &newer, "HEAD"],
    )
    .await;
    assert!(at.workspace.join("landed.txt").exists());
    assert_eq!(
        *hub.published.lock().unwrap(),
        std::slice::from_ref(&shipped.head)
    );
    let noted = format!("refs/aura/published/{BRANCH}");
    assert_eq!(
        git(&at.workspace, &["rev-parse", &noted]).await,
        shipped.head
    );

    // The next ship asks from what the hub sent, and has nothing to merge.
    std::fs::write(at.workspace.join("more.txt"), b"m").unwrap();
    let again = at.ship(&hub).await.expect("shipped");
    assert_eq!(
        again.pulled,
        format!("up to date with main ({})", &newer[..7])
    );
    assert_eq!(hub.had.lock().unwrap()[1], newer);
    assert_eq!(git(&at.workspace, &["rev-parse", &noted]).await, again.head);
}

#[tokio::test]
async fn a_target_that_conflicts_stops_the_ship_and_says_how_to_merge_it() {
    if !git_available() {
        return;
    }
    let at = Seeded::new().await;
    Seeded::commit(&at.upstream, "a.txt", "theirs").await;
    std::fs::write(at.workspace.join("a.txt"), b"mine").unwrap();
    let hub = at.hub(None);

    let err = at.ship(&hub).await.expect_err("a conflict");
    let GitToolError::TargetConflict {
        reference, files, ..
    } = &err
    else {
        panic!("{err}");
    };
    assert_eq!(
        (reference.as_str(), files.as_slice()),
        (SENT, &["a.txt".to_string()][..])
    );
    let said = err.to_string();
    assert!(said.contains("git merge refs/aura/target/main"), "{said}");
    assert!(
        hub.published.lock().unwrap().is_empty(),
        "nothing published"
    );
    assert!(
        !at.workspace.join(".git/MERGE_HEAD").exists(),
        "no merge left"
    );
    assert_eq!(std::fs::read(at.workspace.join("a.txt")).unwrap(), b"mine");
    let head = git(&at.workspace, &["rev-parse", "HEAD"]).await;
    assert_ne!(head, at.seed, "the agent's commit stays on its branch");
}

#[tokio::test]
async fn a_hub_that_cannot_send_the_target_stops_no_ship() {
    if !git_available() {
        return;
    }
    let at = Seeded::new().await;
    Seeded::commit(&at.upstream, "landed.txt", "someone else's").await;
    std::fs::write(at.workspace.join("fix.txt"), b"f").unwrap();
    // An app from before the call answers it as a tool it doesn't know.
    let hub = at.hub(Some("unknown tool"));

    let shipped = at.ship(&hub).await.expect("shipped");
    let pulled = &shipped.pulled;
    assert!(
        pulled.starts_with("skipped: the hub did not send the newest `main`"),
        "{pulled}"
    );
    assert!(pulled.contains("unknown tool"), "{pulled}");
    assert!(!at.workspace.join("landed.txt").exists());
    assert_eq!(
        *hub.published.lock().unwrap(),
        std::slice::from_ref(&shipped.head)
    );
}

#[tokio::test]
async fn the_check_of_a_merged_ship_covers_what_the_branch_changed_since_the_target() {
    if !git_available() {
        return;
    }
    let at = Seeded::new().await;
    let base = at.upstream.join("base-seen");
    let check = format!(
        "preship = 'echo \"$AURA_QUEUE_BASE\" > \"{}\"'\n",
        base.display()
    );
    std::fs::create_dir_all(at.upstream.join(".aura")).unwrap();
    let newer = Seeded::commit(&at.upstream, ".aura/merge-queue.toml", &check).await;
    std::fs::write(at.workspace.join("fix.txt"), b"f").unwrap();
    let hub = at.hub(None);

    let shipped = at.ship(&hub).await.expect("shipped");
    let said = shipped.preship.expect("the newer target names a check");
    assert!(said.contains("against main as the hub sent it"), "{said}");
    assert_eq!(std::fs::read_to_string(&base).unwrap().trim(), newer);
}

#[tokio::test]
async fn a_new_task_starts_from_the_newest_target_its_hub_sends() {
    if !git_available() {
        return;
    }
    let at = Seeded::new().await;
    let newer = Seeded::commit(&at.upstream, "landed.txt", "someone else's").await;
    let start = |hub: Arc<Hub>, task: &'static str| {
        let sandbox = crate::sandbox::Sandbox::new(&at.workspace).unwrap();
        let mut ctx = ToolContext::new(sandbox, crate::ToolConfig::default());
        ctx.ship_relay = Some(hub);
        async move {
            let args = serde_json::json!({"task": task});
            let result = GitStartTaskTool.execute(&ctx, args).await.expect("started");
            let json = String::from_utf8_lossy(&result.stdout).to_string();
            serde_json::from_str::<serde_json::Value>(&json).expect("json")
        }
    };

    // A hub that can't send it: the task starts where the machine was seeded.
    let started = start(at.hub(Some("the app is closed")), "first").await;
    assert_eq!(started["base"], at.seed);

    let started = start(at.hub(None), "second").await;
    assert_eq!(started["base"], newer);
    let from = started["from"].as_str().expect("from");
    assert!(from.contains("main as the hub sent it"), "{from}");
    assert_eq!(git(&at.workspace, &["rev-parse", SENT]).await, newer);
}
