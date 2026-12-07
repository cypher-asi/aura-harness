//! Two channels whose projects are separate clones of one repo (each its
//! own common git dir, one `origin`) share that repo's one merge queue:
//! a push from either goes there, and both QUEUE tabs show it. A second
//! queue would start the repo's cloud runner again, and each start hands
//! the runner a fresh token that knocks out the other queue's.

use super::support::open_project;
use super::*;
use crate::event_loop::factory::repos::queue_repo;
use crate::event_loop::factory::service::QueueService;
use aura_exec_merge_queue::{
    Integrator, Limits, MergeEntry, MergeQueue, MergeRequest, Origin, QueuedPush, RepoPaths,
    RunOutcome, QUEUE_FILE,
};
use aura_ui::events::ChannelCommand;
use std::path::Path;

/// Never asked to land anything: the queue is only written to here.
struct Unused;

#[async_trait]
impl Integrator for Unused {
    async fn integrate(&self, _entry: &MergeEntry) -> RunOutcome {
        RunOutcome::Failed("not in this test".into())
    }
}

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

/// A bare origin under `root` with one commit on main, and two separate
/// clones of it, `a` and `b`.
fn two_clones(root: &Path) -> (std::path::PathBuf, std::path::PathBuf) {
    let origin = root.join("origin.git");
    let seed = root.join("seed");
    std::fs::create_dir_all(&seed).unwrap();
    git(root, &["init", "-q", "--bare", "-b", "main", "origin.git"]);
    git(&seed, &["init", "-q", "-b", "main"]);
    std::fs::write(seed.join("README"), "x").unwrap();
    git(&seed, &["add", "-A"]);
    git(&seed, &["commit", "-qm", "seed"]);
    let url = origin.to_string_lossy().into_owned();
    git(&seed, &["push", "-q", &url, "main"]);
    for name in ["a", "b"] {
        git(root, &["clone", "-q", &url, name]);
    }
    (root.join("a"), root.join("b"))
}

/// Give the queue of `dir`'s repo one push.
async fn queue_a_push(dir: &Path, work: &Path) {
    let repo = RepoPaths::of(dir).await.unwrap().with_work_root(work);
    let queue = MergeQueue::open(repo, Arc::new(Unused), Limits::default())
        .await
        .unwrap();
    let push = QueuedPush {
        branch: "aura/early".to_string(),
        // No such commit: a processor fails it before any worktree.
        head: "0000000000000000000000000000000000000001".to_string(),
        remote: None,
    };
    queue
        .enqueue(MergeRequest {
            push,
            origin: Origin::default(),
        })
        .await
        .unwrap();
}

/// A local channel `slug` on the project in `dir`; its id.
async fn channel_on(
    state: &mut LoopState<'_>,
    links: &mpsc::Sender<auth::LinkOutcome>,
    hub: &AgentHub,
    dir: &Path,
    slug: &str,
) -> String {
    let (project_id, _) = open_project(hub, dir);
    let create = UiEvent::CreateChannel {
        slug: slug.to_string(),
        title: slug.to_string(),
        description: String::new(),
        project_id: Some(project_id),
        placement: aura_ui::host::PlacementView::Local,
        working_folder: None,
        target_branch: None,
        repo: aura_ui::events::ChannelRepoSetup::None,
    };
    handle_ui_event(state, create, links).await;
    hub.channels
        .as_ref()
        .unwrap()
        .by_slug(slug)
        .unwrap()
        .unwrap()
        .id
}

/// The next `SetMergeQueue` for `channel_id` that `commands` gets.
async fn next_queue(
    commands: &mut mpsc::Receiver<UiCommand>,
    channel_id: &str,
) -> aura_ui::events::MergeQueueView {
    loop {
        let command = tokio::time::timeout(Duration::from_secs(10), commands.recv())
            .await
            .expect("the queue was sent")
            .expect("the service is running");
        if let UiCommand::Channel(ChannelCommand::SetMergeQueue {
            channel_id: id,
            queue,
        }) = command
        {
            if id == channel_id {
                return queue;
            }
        }
    }
}

#[tokio::test]
async fn a_clones_channel_shares_its_repos_one_queue() {
    let (fixture, mut commands) = fixture();
    let mut b = borrowed(&fixture);
    let links = b.links.clone();
    let mut state = loop_state(&fixture, &mut b);
    let (root, work) = (TempDir::new().unwrap(), TempDir::new().unwrap());
    let (clone_a, clone_b) = two_clones(root.path());
    queue_a_push(&clone_a, work.path()).await;
    let _a = channel_on(&mut state, &links, &fixture.hub, &clone_a, "a").await;
    let channel_b = channel_on(&mut state, &links, &fixture.hub, &clone_b, "b").await;
    let _ = drain(&mut commands);

    // A push from clone b goes to clone a's queue, the one with entries.
    let (a, b_repo) = (
        RepoPaths::of(&clone_a).await.unwrap(),
        RepoPaths::of(&clone_b).await.unwrap(),
    );
    assert_ne!(a.common, b_repo.common, "separate clones");
    let shared = queue_repo(&fixture.hub, &clone_b).await.unwrap();
    assert_eq!(shared.common, a.common);

    // Channel b's QUEUE tab shows that queue.
    let (tx, mut sent) = mpsc::channel(64);
    let quit = tokio_util::sync::CancellationToken::new();
    let service = QueueService::new(Arc::clone(&fixture.hub), tx, quit.clone());
    service.show(&channel_b).await;
    let queue = next_queue(&mut sent, &channel_b).await;
    let branches: Vec<&str> = queue.entries.iter().map(|e| e.branch.as_str()).collect();
    assert_eq!(branches, ["aura/early"], "{queue:?}");
    // And clone b got no queue of its own.
    assert!(!b_repo.queue_dir().join(QUEUE_FILE).exists());
    quit.cancel();
}
