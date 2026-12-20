//! A branch shipped on a machine without `origin`, end to end: the real
//! node bundles it, the hub takes it into the project and publishes it,
//! and the merge queue's admission gets a push it can fetch from
//! `origin`. Before this path, the queue took the push as it came and
//! failed it: "commit ... is gone (was the branch force-pushed?)".

use super::*;
use crate::event_loop::factory::service::admission::brought_home;
use aura_engine_cloud::workspace::HUB_HEAD_REF;
use aura_exec_merge_queue::{
    GitIntegrator, Limits, MergeEntry, MergeQueue, MergeRequest, MergeStatus, Origin, QueueConfig,
    QueuedPush, RepoPaths,
};

/// The branch the agent's machine is pinned to.
const PIN: &str = "aura/re36-re36";

fn git_out(dir: &Path, args: &[&str]) -> Option<String> {
    let out = crate::test_git::command()
        .arg("-C")
        .arg(dir)
        .args(args)
        .output()
        .expect("git");
    out.status
        .success()
        .then(|| String::from_utf8_lossy(&out.stdout).trim().to_string())
}

fn commit(dir: &Path, file: &str, text: &str) -> String {
    std::fs::write(dir.join(file), text).expect("write");
    git(dir, &["add", "-A"]);
    git(dir, &["commit", "-q", "-m", text]);
    git_out(dir, &["rev-parse", "HEAD"]).expect("head")
}

/// The project on `main` with its bare `origin`, and the node's
/// workspace seeded from it the way a managed slot is: no remote, the
/// agent's branch at the seeded commit. Returns (project, origin,
/// workspace).
fn seeded(p: &Placed) -> (PathBuf, PathBuf, PathBuf) {
    let project = p.hub_dir.path().join("project");
    let origin = p.hub_dir.path().join("origin.git");
    let ws = p.node_dir.path().join("ws");
    git(p.hub_dir.path(), &["init", "-q", "--bare", "origin.git"]);
    git(&project, &["init", "-q", "-b", "main"]);
    commit(&project, "README", "seeded");
    let url = origin.display().to_string();
    git(&project, &["remote", "add", "origin", &url]);
    git(&project, &["push", "-q", "origin", "main"]);
    let _ = std::fs::remove_dir_all(&ws);
    let (from, to) = (project.display().to_string(), ws.display().to_string());
    git(p.node_dir.path(), &["clone", "-q", &from, &to]);
    git(&ws, &["remote", "remove", "origin"]);
    git(&ws, &["update-ref", HUB_HEAD_REF, "HEAD"]);
    git(&ws, &["checkout", "-q", "-B", PIN]);
    let placed = PlacedAgent {
        branch: Some(PIN.to_string()),
        ..placement(project.clone())
    };
    hooks::insert_placement(&p.hub, p.agent.to_hex(), placed);
    (project, origin, ws)
}

fn shipped(head: &str) -> QueuedPush {
    QueuedPush {
        branch: PIN.to_string(),
        head: head.to_string(),
        remote: None,
    }
}

#[tokio::test]
async fn a_cloud_ship_without_origin_is_admitted_as_a_push_to_origin() {
    let p = placed(CloudConfig::defaults()).await;
    let (project, origin, ws) = seeded(&p);
    let head = commit(&ws, "fix.rs", "the member's fix");
    let on_origin = || git_out(&origin, &["rev-parse", "-q", "--verify", PIN]);
    assert_eq!(on_origin(), None);
    let commit_here = format!("{head}^{{commit}}");
    assert_eq!(
        git_out(&project, &["rev-parse", "-q", "--verify", &commit_here]),
        None,
        "only the machine has the commit: what the queue called gone"
    );

    let admitted = brought_home(Some(&p.hub), p.agent, shipped(&head)).await;
    let admitted = admitted.expect("brought home");
    assert_eq!(admitted.remote.as_deref(), Some("origin"));
    assert_eq!((admitted.branch.as_str(), &admitted.head), (PIN, &head));
    assert_eq!(on_origin().as_deref(), Some(head.as_str()));
    assert!(git_out(&project, &["rev-parse", "-q", "--verify", &commit_here]).is_some());
    assert_eq!(
        git_out(&project, &["status", "--porcelain"]).as_deref(),
        Some(""),
        "the user's checkout is as it was"
    );
    assert_eq!(
        git_out(&project, &["rev-parse", "--abbrev-ref", "HEAD"]).as_deref(),
        Some("main")
    );
}

#[tokio::test]
async fn a_push_that_needs_no_hub_is_admitted_as_it_came() {
    let p = placed(CloudConfig::defaults()).await;
    let (_project, origin, ws) = seeded(&p);
    let head = commit(&ws, "fix.rs", "the member's fix");
    // The machine pushed it itself.
    let pushed = QueuedPush {
        remote: Some("origin".to_string()),
        ..shipped(&head)
    };
    let same = brought_home(Some(&p.hub), p.agent, pushed.clone()).await;
    assert_eq!(same.as_ref(), Ok(&pushed));
    // An agent on this computer, and an app with no cloud hub.
    let local = AgentId::new([9; 32]);
    for cloud in [Some(p.hub.as_ref()), None] {
        let same = brought_home(cloud, local, shipped(&head)).await;
        assert_eq!(same, Ok(shipped(&head)));
    }
    let untouched = git_out(&origin, &["rev-parse", "-q", "--verify", PIN]);
    assert_eq!(untouched, None, "nothing was published for them");
}

#[tokio::test]
async fn a_branch_the_hub_cannot_publish_is_not_admitted_and_says_why() {
    let p = placed(CloudConfig::defaults()).await;
    let (_project, origin, ws) = seeded(&p);
    let head = commit(&ws, "fix.rs", "the member's fix");
    // Someone else's commit sits on origin's branch: replacing it would
    // drop their work.
    git(&ws, &["checkout", "-q", "-b", "theirs", HUB_HEAD_REF]);
    commit(&ws, "theirs.rs", "a reviewer's commit");
    let (url, spec) = (origin.display().to_string(), format!("theirs:{PIN}"));
    git(&ws, &["push", "-q", &url, &spec]);
    let theirs = git_out(&origin, &["rev-parse", PIN]);

    let refused = brought_home(Some(&p.hub), p.agent, shipped(&head)).await;
    let refused = refused.expect_err("not admitted");
    assert_eq!(refused.branch, PIN);
    let why = &refused.why;
    assert!(why.contains("could not publish"), "{why}");
    assert!(why.contains("has commits this branch lacks"), "{why}");
    assert_eq!(git_out(&origin, &["rev-parse", PIN]), theirs);
}

/// Queue `push` in the project's merge queue, which lands with real git
/// and no checks, and run it: how its entry ended.
async fn queued_and_run(p: &Placed, project: &Path, push: QueuedPush) -> MergeEntry {
    let work = p.hub_dir.path().join("queue-work");
    let repo = RepoPaths::of(project)
        .await
        .expect("repo")
        .with_work_root(&work);
    let config = QueueConfig::unchecked("main");
    let integrator = Arc::new(GitIntegrator::new(repo.clone(), config));
    let queue = MergeQueue::open(repo, integrator, Limits::default())
        .await
        .expect("queue");
    let processor = queue.processor().await.expect("lock").expect("processor");
    let request = MergeRequest {
        push,
        origin: Origin::default(),
    };
    queue.enqueue(request).await.expect("queued");
    let ended = processor.process_next().await.expect("ran");
    ended.expect("an entry")
}

#[tokio::test]
async fn the_ship_as_it_was_queued_before_fails_as_gone() {
    let p = placed(CloudConfig::defaults()).await;
    let (project, origin, ws) = seeded(&p);
    let head = commit(&ws, "fix.rs", "the member's fix");
    // What the hub did: queue the machine's marker as it came.
    let entry = queued_and_run(&p, &project, shipped(&head)).await;
    assert_eq!(entry.status, MergeStatus::Failed);
    let why = entry.detail.unwrap_or_default();
    assert!(why.contains("is gone"), "{why}");
    assert_eq!(
        git_out(&origin, &["rev-parse", "-q", "--verify", PIN]),
        None
    );
}

#[tokio::test]
async fn the_entry_of_a_cloud_ship_brought_home_lands_on_origins_target() {
    let p = placed(CloudConfig::defaults()).await;
    let (project, origin, ws) = seeded(&p);
    let head = commit(&ws, "fix.rs", "the member's fix");
    let admitted = brought_home(Some(&p.hub), p.agent, shipped(&head)).await;
    let admitted = admitted.expect("brought home");
    let entry = queued_and_run(&p, &project, admitted).await;
    assert_eq!(entry.status, MergeStatus::Merged, "{:?}", entry.detail);
    assert_eq!(entry.remote.as_deref(), Some("origin"));
    assert_eq!((entry.branch.as_str(), &entry.head), (PIN, &head));
    let landed = git_out(&origin, &["rev-parse", "main"]);
    assert_eq!(
        landed.as_deref(),
        Some(head.as_str()),
        "the commit is on main"
    );
}

/// What the hub's fallback for a node without the bundle route rests on:
/// a node serves the workspace's git object files as it serves any file.
#[tokio::test]
async fn a_node_serves_its_workspaces_git_object_files() {
    let p = placed(CloudConfig::defaults()).await;
    let (_project, _origin, ws) = seeded(&p);
    let head = commit(&ws, "fix.rs", "the member's fix");
    let (fan, rest) = head.split_at(2);
    let file = format!(".git/objects/{fan}/{rest}");
    let on_disk = std::fs::read(ws.join(&file)).expect("a loose object");
    let asked = Path::new(WORKSPACE_DIR).join(&file);
    let part = p.hub.read_file_part(p.agent, &asked, 0, 1 << 20).await;
    let part = part.expect("the node serves it");
    assert_eq!(part.file_size, on_disk.len() as u64);
    assert_eq!(part.bytes, on_disk);
}
