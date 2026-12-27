//! The desktop processes share only the checkout and persisted request.
//! Substitute managed discovery/staging; keep the real queue drain and Git fence.
use super::super::tests::{hook_in, Unused};
use super::*;
use aura_exec_merge_queue::lease::{Fenced, LeaseTimes, Ownership, RemoteLease, LEASE_REF};
use aura_exec_merge_queue::runner::{CheckConfinement, QueueRunner, RunnerSpec};
use aura_exec_merge_queue::{MergeRequest, MergeStatus, Origin, QueuedPush};
use std::sync::Arc;
use std::time::Duration;
use tokio::process::Command;
use tokio::time::timeout;

const MAIN: &str = "refs/heads/main";
const PHASE: &str = "AURA_DISPOSABLE_HANDOFF_PHASE";

async fn git(dir: &Path, args: &[&str]) -> String {
    let out = timeout(
        Duration::from_secs(15),
        Command::new("git")
            .current_dir(dir)
            .args(args)
            .kill_on_drop(true)
            .output(),
    )
    .await
    .unwrap()
    .unwrap();
    assert!(
        out.status.success(),
        "{args:?}: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    String::from_utf8(out.stdout).unwrap().trim().to_owned()
}

async fn setup(root: &Path) {
    git(root, &["init", "--bare", "-b", "main", "remote"]).await;
    for name in ["old", "desktop", "runner"] {
        git(root, &["clone", "remote", name]).await;
        let dir = root.join(name);
        git(&dir, &["config", "user.name", "Fixture"]).await;
        git(&dir, &["config", "user.email", "fixture@example.invalid"]).await;
        git(&dir, &["config", "commit.gpgsign", "false"]).await;
        if name == "old" {
            git(&dir, &["commit", "--allow-empty", "-m", "base"]).await;
            git(&dir, &["push", "origin", "main"]).await;
        }
    }
}

async fn desktop(root: &Path, phase: &str) {
    let status = timeout(
        Duration::from_secs(60),
        Command::new(std::env::current_exe().unwrap())
            .args(["intent::restart_tests::desktop_child", "--nocapture"])
            .current_dir(root.join("desktop"))
            .env(PHASE, phase)
            .kill_on_drop(true)
            .status(),
    )
    .await
    .unwrap()
    .unwrap();
    assert!(status.success());
    assert!(fs::try_exists(root.join("desktop").join(phase))
        .await
        .unwrap());
}

#[tokio::test]
async fn desktop_child() {
    let Ok(phase) = std::env::var(PHASE) else {
        return;
    };
    let top = std::env::current_dir().unwrap();
    let (hook, paths) = hook_in(&top);
    hook.open_gate();
    let repo = RepoRef {
        owner: "fixture".into(),
        name: "queue".into(),
    };
    eprintln!("{phase} pid={}", std::process::id());
    if phase == "request" {
        request_during_skew(hook, repo).await;
    } else {
        assert_eq!(phase, "restart");
        let queue = MergeQueue::open(
            paths,
            Arc::new(Unused),
            aura_exec_merge_queue::Limits::default(),
        )
        .await
        .unwrap();
        assert_eq!(hook.lease.claim().await, Ownership::Owned);
        refuse_first(&hook, &queue, &repo).await;
        hook.reconcile_with(
            &queue,
            &tokio_util::sync::CancellationToken::new(),
            async || Some(((), "account".into(), repo, "main".into())),
            async |(), _, slot, _| {
                let _reservation = queue.reserve_drained().unwrap();
                let local = hook.lease.peek().await.unwrap().unwrap();
                assert_eq!(local.epoch, 2);
                slot.clear().await?;
                assert_eq!(hook.transfer(&local, "fixture").await?, 3);
                Ok(())
            },
        )
        .await
        .unwrap();
        assert!(!hook.gate.load(Ordering::SeqCst));
        assert!(!fs::try_exists(hook.intent_path().unwrap()).await.unwrap());
    }
    fs::write(top.join(phase), b"done").await.unwrap();
}

async fn request_during_skew(mut hook: RunnerHook, repo: RepoRef) {
    // Use a fixed clock inside the predecessor's skew window. The
    // restarted process uses real time, after that window has passed.
    let expiry = hook.lease.peek().await.unwrap().unwrap().expires_at;
    let now = expiry + chrono::Duration::seconds(1);
    let lease = Arc::try_unwrap(hook.lease).ok().unwrap();
    hook.lease = Arc::new(lease.with_clock(Arc::new(move || now)));
    assert!(matches!(hook.lease.claim().await, Ownership::HeldBy { .. }));
    let slot = hook.replace_intent().await.unwrap();
    let pending = hook
        .defer(&slot, Some("account".into()), repo, "main".into())
        .await
        .unwrap_err();
    assert!(pending.contains("pending"));
}

async fn refuse_first(hook: &super::super::RunnerHook, queue: &MergeQueue, repo: &RepoRef) {
    let before = hook.lease.peek().await.unwrap();
    let refusal = hook
        .reconcile_with(
            queue,
            &tokio_util::sync::CancellationToken::new(),
            async || Some(((), "account".into(), repo.clone(), "main".into())),
            async |(), _, slot, _| {
                let _reservation = queue.reserve_drained().unwrap();
                slot.clear().await?;
                Err("stage refused".into())
            },
        )
        .await;
    assert_eq!(refusal.unwrap_err(), "stage refused");
    assert_eq!(hook.lease.peek().await.unwrap(), before);
    assert!(hook.gate.load(Ordering::SeqCst));
    // No automatic replay. Model an explicit second user request.
    assert!(!fs::try_exists(hook.intent_path().unwrap()).await.unwrap());
    let slot = hook.replace_intent().await.unwrap();
    hook.defer(&slot, Some("account".into()), repo.clone(), "main".into())
        .await
        .unwrap_err();
}

async fn refs(root: &Path) -> String {
    git(&root.join("remote"), &["rev-parse", MAIN, LEASE_REF]).await
}

async fn enqueue(root: &Path, runner: &QueueRunner) -> String {
    let agent = root.join("desktop");
    let branch = "aura/fixture";
    git(&agent, &["checkout", "-b", branch]).await;
    fs::write(agent.join("tested"), b"fixture").await.unwrap();
    git(&agent, &["add", "tested"]).await;
    git(&agent, &["commit", "-m", "fixture change"]).await;
    git(&agent, &["push", "origin", branch]).await;
    let head = git(&agent, &["rev-parse", "HEAD"]).await;
    runner
        .enqueue(MergeRequest {
            push: QueuedPush {
                branch: branch.into(),
                head: head.clone(),
                remote: Some("origin".into()),
            },
            origin: Origin::default(),
        })
        .await
        .unwrap();
    head
}

async fn wait_for_merge(runner: &QueueRunner, head: &str) {
    loop {
        for entry in runner.page(10).await.entries {
            if entry.head == head && entry.status.is_finished() {
                assert_eq!(entry.status, MergeStatus::Merged, "{entry:?}");
                assert_eq!(entry.attempts, 1);
                return;
            }
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
}

async fn land(root: &Path, observer: &RemoteLease) {
    let assigned = observer.peek().await.unwrap().unwrap();
    assert_eq!(assigned.owner, "runner:fixture");
    assert_eq!(assigned.epoch, 3);
    let before = refs(root).await;
    let spec = RunnerSpec {
        repository_id: None,
        repo: root.join("runner"),
        work: root.join("work"),
        remote: "origin".into(),
        owner: assigned.owner.clone(),
        checks: CheckConfinement::Unconfined,
    };
    let runner = QueueRunner::standby(spec, None, LeaseTimes::default(), 3)
        .await
        .unwrap();
    let renewed = loop {
        if let Some(record) = runner.confirmed_lease().await.unwrap() {
            break record;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    };
    assert_eq!(renewed.owner, assigned.owner);
    assert_eq!(renewed.epoch, assigned.epoch);
    assert!(renewed.expires_at > assigned.expires_at);
    let after = refs(root).await;
    assert_eq!(before.lines().next(), after.lines().next());
    assert_ne!(before, after);
    let head = enqueue(root, &runner).await;
    wait_for_merge(&runner, &head).await;
    runner.stop().await;
    let confirmed = runner.confirmed_lease().await.unwrap().unwrap();
    assert_eq!(confirmed, observer.peek().await.unwrap().unwrap());
    assert_eq!(confirmed.epoch, 3);
    let landed = refs(root).await;
    git(
        &root.join("remote"),
        &["merge-base", "--is-ancestor", &head, MAIN],
    )
    .await;
    assert_ne!(after.lines().next(), landed.lines().next());
    assert_ne!(after.lines().next_back(), landed.lines().next_back());
    eprintln!("runner epoch 3 (main, lease) assigned={before} renewed={after} landed={landed}");
}

#[tokio::test]
async fn restart_through_fenced_landing() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    setup(root).await;
    let old = root.join("old");
    let times = LeaseTimes::default();
    let past = Utc::now() - times.ttl - times.skew - chrono::Duration::seconds(1);
    let stale = RemoteLease::new(old.clone(), "origin", "hub:previous", times)
        .with_clock(Arc::new(move || past));
    assert_eq!(stale.claim().await, Ownership::Owned);
    desktop(root, "request").await;
    desktop(root, "restart").await;
    timeout(Duration::from_secs(75), land(root, &stale))
        .await
        .unwrap();
    let landed = refs(root).await;
    // Make a fast-forward so only the lease can reject this push.
    git(&old, &["fetch", "origin", "main"]).await;
    git(&old, &["reset", "--hard", "FETCH_HEAD"]).await;
    git(&old, &["commit", "--allow-empty", "-m", "stale"]).await;
    assert_eq!(
        stale.push_fenced("HEAD", MAIN).await.unwrap(),
        Fenced::NotOwner
    );
    assert_eq!(refs(root).await, landed);
}
