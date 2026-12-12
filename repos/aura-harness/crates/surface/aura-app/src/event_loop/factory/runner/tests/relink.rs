//! The live feed followed is the current link's, even while merges keep
//! the queue busy across a recycle.

use super::*;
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
