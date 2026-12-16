//! The live feed followed is the current link's, even while merges keep
//! the queue busy across a recycle.

use super::*;
use aura_exec_merge_queue::lease::LeaseSeen;
use aura_exec_merge_queue::runner::{
    EnqueueAnswer, EnqueueRequest, RunnerApi, RunnerError, RunnerPage, RunnerSpec,
};
use aura_exec_merge_queue::{EntryId, LiveEvent, LiveKind, MergeRequest, Origin, QueuedPush};
use tokio::sync::mpsc;

/// A runner whose feed sends `events`, then stays open saying nothing.
#[derive(Default)]
struct Feeding {
    events: Vec<LiveEvent>,
    open: std::sync::Mutex<Vec<mpsc::Sender<LiveEvent>>>,
}

#[async_trait::async_trait]
impl RunnerApi for Feeding {
    async fn start(&self, _spec: &RunnerSpec) -> Result<RunnerPage, RunnerError> {
        Ok(RunnerPage::default())
    }
    async fn enqueue(&self, _request: &EnqueueRequest) -> Result<EnqueueAnswer, RunnerError> {
        Err(RunnerError("not in this test".into()))
    }
    async fn page(&self, _finished: usize) -> Result<RunnerPage, RunnerError> {
        Ok(RunnerPage::default())
    }
    async fn handoff(
        &self,
        _entries: Vec<aura_exec_merge_queue::MergeEntry>,
    ) -> Result<usize, RunnerError> {
        Err(RunnerError("not in this test".into()))
    }
    async fn release(&self) -> Result<RunnerPage, RunnerError> {
        Ok(RunnerPage::default())
    }
    async fn live(&self) -> Result<mpsc::Receiver<LiveEvent>, RunnerError> {
        let (tx, rx) = mpsc::channel(16);
        for event in &self.events {
            let _ = tx.try_send(event.clone());
        }
        lock(&self.open).push(tx);
        Ok(rx)
    }
}

/// The hub's queue in `dir`, with `aura/a` at `h-a` waiting: busy.
async fn busy_queue(repo: RepoPaths) -> MergeQueue {
    let limits = aura_exec_merge_queue::Limits::default();
    let queue = MergeQueue::open(repo, Arc::new(Unused), limits)
        .await
        .unwrap();
    let push = QueuedPush {
        branch: "aura/a".to_string(),
        head: "h-a".to_string(),
        remote: None,
    };
    let request = MergeRequest {
        push,
        origin: Origin::default(),
    };
    queue.enqueue(request).await.unwrap();
    queue
}

#[tokio::test]
async fn a_user_can_resume_a_held_unlinked_queue_after_runner_expiry() {
    let dir = tempfile::tempdir().unwrap();
    let (hook, repo) = hook_in(dir.path());
    let queue = busy_queue(repo).await;
    let (starts, start) = counted();
    hook.start_processor_when_local(start);
    hook.handoff_held();
    let now = chrono::Utc::now();
    let owner = "runner:aura-queue-test".to_string();
    for refused in [
        None, // no user request or no successful lease read
        Some(LeaseSeen::None),
        Some(LeaseSeen::Live {
            owner: owner.clone(),
            until: now,
        }),
        Some(LeaseSeen::Expired {
            owner: "hub:other".into(),
            at: now,
        }),
    ] {
        assert!(hook.to_local(&queue, refused.as_ref()).await.is_err());
        assert!(!hook.gate.load(Ordering::SeqCst));
        assert!(!hook.local_token().is_cancelled());
    }
    let expired = LeaseSeen::Expired { owner, at: now };
    let known = started_hook(dir.path());
    assert!(known.to_local(&queue, Some(&expired)).await.is_err());
    assert!(!known.gate.load(Ordering::SeqCst));

    hook.to_local(&queue, Some(&expired)).await.unwrap();
    assert!(hook.gate.load(Ordering::SeqCst));
    assert!(hook.local_token().is_cancelled());
    assert!(!hook.lease.holds().await, "eligibility is not ownership");
    assert_eq!(starts.load(Ordering::SeqCst), 1);
    let entries = queue.entries().await;
    assert_eq!(entries.len(), 1);
    assert_eq!(entries[0].head, "h-a");
    assert_eq!(entries[0].status, MergeStatus::Queued);
}

#[tokio::test]
async fn unlinked_recovery_requires_a_readable_journal_without_an_active_run() {
    let dir = tempfile::tempdir().unwrap();
    let (hook, repo) = hook_in(dir.path());
    let store = aura_exec_merge_queue::QueueStore::new(repo.queue_dir());
    let queue = busy_queue(repo).await;
    let now = chrono::Utc::now();
    let expired = LeaseSeen::Expired {
        owner: "runner:aura-queue-test".into(),
        at: now,
    };
    let (mut journal, _) = store.load().unwrap();
    journal.claim_next(now).unwrap();
    store.save(&journal).unwrap();
    assert!(hook.to_local(&queue, Some(&expired)).await.is_err());
    let file = queue
        .repo()
        .queue_dir()
        .join(aura_exec_merge_queue::QUEUE_FILE);
    std::fs::write(&file, b"invalid").unwrap();
    assert!(hook.to_local(&queue, Some(&expired)).await.is_err());
    assert_eq!(std::fs::read(file).unwrap(), b"invalid");
    assert!(!hook.gate.load(Ordering::SeqCst));
    assert!(!hook.local_token().is_cancelled());
}

/// A feed line of `aura/a`'s run saying `text`.
fn line(text: &str) -> LiveEvent {
    LiveEvent {
        id: EntryId::new("q7"),
        branch: "aura/a".to_string(),
        head: "h-a".to_string(),
        at: chrono::Utc::now(),
        kind: LiveKind::Line {
            text: text.to_string(),
            tone: aura_exec_merge_queue::Tone::Plain,
        },
    }
}

/// Wait until `queue`'s feed has the line `text`.
async fn heard(queue: &MergeQueue, text: &str) {
    loop {
        let (sent, _) = queue.feed().subscribe();
        let said = |event: &LiveEvent| matches!(&event.kind, LiveKind::Line { text: said, .. } if said == text);
        if sent.iter().any(said) {
            return;
        }
        tokio::time::sleep(Duration::from_secs(1)).await;
    }
}

/// 2026-12-11: the runner was recycled as a round started, and its four
/// merges showed "no word from the run" for 20 minutes while they built
/// and tested: the hub followed the old link's feed for as long as the
/// queue stayed busy.
#[tokio::test(start_paused = true)]
async fn a_runner_linked_anew_while_merges_run_is_followed_at_once() {
    let dir = tempfile::tempdir().unwrap();
    let (hook, repo) = hook_in(dir.path());
    let hook = Arc::new(hook);
    let queue = busy_queue(repo).await;
    let link = |api: Feeding| {
        let (lease, gate) = (hook.lease(), Arc::clone(&hook.gate));
        Arc::new(RunnerLink::new(Arc::new(api), queue.clone(), lease, gate))
    };
    *hook.link.write().await = Some(link(Feeding::default()));
    let quit = CancellationToken::new();
    let following = tokio::spawn(Arc::clone(&hook).follow_live(queue.clone(), quit.clone()));
    tokio::time::sleep(BUSY_POLL).await;

    let recycled = Feeding {
        events: vec![line("test: 340 of 900")],
        ..Feeding::default()
    };
    *hook.link.write().await = Some(link(recycled));
    let heard = heard(&queue, "test: 340 of 900");
    // A poll to see the new link, then the feed's first retry (2 s).
    let within = BUSY_POLL * 2 + Duration::from_secs(2);
    assert!(
        tokio::time::timeout(within, heard).await.is_ok(),
        "the new link's feed reaches the hub's queue"
    );
    quit.cancel();
    following.await.unwrap();
}
