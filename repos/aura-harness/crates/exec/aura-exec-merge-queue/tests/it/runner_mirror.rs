//! What the QUEUE tab reads while a cloud runner lands: the hub's
//! mirror of the runner's queue. The runner's run under test shows as
//! testing, with when it started; the hub names entries as the runner
//! does, even ones it queued on its own; and a push while its branch is
//! under test is one entry, not two.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use aura_exec_merge_queue::lease::{LeaseTimes, RemoteLease};
use aura_exec_merge_queue::runner::{
    EnqueueAnswer, EnqueueRequest, RunnerApi, RunnerError, RunnerLink, RunnerPage, RunnerSpec,
};
use aura_exec_merge_queue::{
    waits, EntryId, Integrator, Limits, LiveEvent, LiveKind, MergeEntry, MergeQueue, MergeRequest,
    MergeStatus, Origin, QueueState, QueuedPush, RepoPaths, RunOutcome, Stage, Tone,
};
use chrono::Utc;
use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Mutex};

const OWNER: &str = "runner:r1";

/// A runner whose queue the test moves by hand, and whose live feed it
/// sends.
struct Scripted {
    state: Mutex<QueueState>,
    /// Its feed, one receiver per socket the hub opens
    live: Mutex<Vec<tokio::sync::mpsc::Receiver<LiveEvent>>>,
}

impl Scripted {
    fn with(&self, edit: impl FnOnce(&mut QueueState)) {
        edit(&mut self.state.lock().unwrap());
    }

    fn entries(&self) -> Vec<MergeEntry> {
        self.state.lock().unwrap().entries.clone()
    }
}

#[async_trait::async_trait]
impl RunnerApi for Scripted {
    async fn start(&self, _spec: &RunnerSpec) -> Result<RunnerPage, RunnerError> {
        self.page(0).await
    }
    async fn enqueue(&self, request: &EnqueueRequest) -> Result<EnqueueAnswer, RunnerError> {
        let mut state = self.state.lock().unwrap();
        let enqueued = state.enqueue(request.request.clone(), Utc::now());
        Ok(EnqueueAnswer::from(&enqueued))
    }
    async fn page(&self, _finished: usize) -> Result<RunnerPage, RunnerError> {
        Ok(RunnerPage {
            entries: self.entries(),
            owner: OWNER.to_string(),
            ..RunnerPage::default()
        })
    }
    async fn handoff(&self, entries: Vec<MergeEntry>) -> Result<usize, RunnerError> {
        let mut state = self.state.lock().unwrap();
        Ok(state.import(entries, Utc::now()).changed)
    }
    async fn release(&self) -> Result<RunnerPage, RunnerError> {
        self.page(0).await
    }
    async fn live(&self) -> Result<tokio::sync::mpsc::Receiver<LiveEvent>, RunnerError> {
        let mut sockets = self.live.lock().unwrap();
        if sockets.is_empty() {
            return Err(RunnerError("no feed".to_string()));
        }
        Ok(sockets.remove(0))
    }
}

struct Never;

#[async_trait::async_trait]
impl Integrator for Never {
    async fn integrate(&self, _entry: &MergeEntry) -> RunOutcome {
        std::future::pending().await
    }
}

fn push(branch: &str, head: &str) -> MergeRequest {
    MergeRequest {
        push: QueuedPush {
            branch: branch.to_string(),
            head: head.to_string(),
            remote: Some("origin".to_string()),
        },
        origin: Origin::default(),
    }
}

fn ids_by_branch(entries: &[MergeEntry]) -> Vec<(String, String, MergeStatus)> {
    entries
        .iter()
        .filter(|entry| !entry.status.is_finished())
        .map(|entry| (entry.branch.clone(), entry.id.to_string(), entry.status))
        .collect()
}

/// The hub's queue, linked to a scripted runner that has taken 14
/// entries of its own before; the folder they live in.
async fn linked() -> (tempfile::TempDir, MergeQueue, Arc<Scripted>, RunnerLink) {
    let dir = tempfile::tempdir().unwrap();
    let repo = RepoPaths::new(
        dir.path().to_path_buf(),
        dir.path().join(".git"),
        &dir.path().join("w"),
    );
    let hub = MergeQueue::open(repo, Arc::new(Never), Limits::default())
        .await
        .unwrap();
    let runner = Arc::new(Scripted {
        state: Mutex::new(QueueState {
            next_seq: 15,
            ..QueueState::default()
        }),
        live: Mutex::new(Vec::new()),
    });
    let lease = Arc::new(RemoteLease::new(
        dir.path().to_path_buf(),
        "origin",
        "hub:h1",
        LeaseTimes::default(),
    ));
    let link = RunnerLink::new(
        Arc::clone(&runner) as Arc<dyn RunnerApi>,
        hub.clone(),
        lease,
        Arc::new(AtomicBool::new(false)),
    );
    (dir, hub, runner, link)
}

fn open(branch: &str, id: &str, status: MergeStatus) -> (String, String, MergeStatus) {
    (branch.to_string(), id.to_string(), status)
}

/// One push each queue took on its own, the next through the hub: both
/// end up named as the runner names them.
async fn both_name_entries_alike(hub: &MergeQueue, runner: &Scripted, link: &RunnerLink) {
    hub.enqueue(push("aura/old", "o1")).await.unwrap();
    runner.with(|state| {
        state.enqueue(push("aura/old", "o1"), Utc::now());
    });
    link.forward(push("aura/x", "x1")).await.unwrap();
    link.poll(10).await;
    let agreed = vec![
        open("aura/old", "q15", MergeStatus::Queued),
        open("aura/x", "q16", MergeStatus::Queued),
    ];
    assert_eq!(
        ids_by_branch(&runner.entries()),
        agreed,
        "named as the runner"
    );
    assert_eq!(ids_by_branch(&hub.entries().await), agreed);
}

/// The runner starts testing `aura/old`: the hub shows it testing, since
/// when, and what the next waits for.
async fn the_runners_test_shows(hub: &MergeQueue, runner: &Scripted, link: &RunnerLink) {
    let started = runner.state.lock().unwrap().claim_next(Utc::now()).unwrap();
    link.poll(10).await;
    let page = hub.page(10).await;
    let testing = page
        .entries
        .iter()
        .find(|e| e.id.as_str() == "q15")
        .unwrap();
    assert_eq!(testing.status, MergeStatus::Running);
    assert_eq!(testing.started_at, started.started_at);
    assert_eq!(testing.tested_by.as_deref(), Some(OWNER));
    let said = waits(&page, "main", Utc::now());
    let line = |id: &str| said.get(&EntryId::new(id)).cloned();
    assert_eq!(
        line("q15").as_deref(),
        Some("being built and tested on the cloud runner")
    );
    assert_eq!(
        line("q16").as_deref(),
        Some("next, after q15 finishes testing")
    );
}

#[tokio::test]
async fn the_tab_shows_the_runners_test_under_one_id_per_entry() {
    let (_dir, hub, runner, link) = linked().await;
    both_name_entries_alike(&hub, &runner, &link).await;
    the_runners_test_shows(&hub, &runner, &link).await;

    // A push of the branch under test is one new entry on both sides.
    link.forward(push("aura/old", "o2")).await.unwrap();
    link.poll(10).await;
    let both = vec![
        open("aura/old", "q15", MergeStatus::Running),
        open("aura/x", "q16", MergeStatus::Queued),
        open("aura/old", "q17", MergeStatus::Queued),
    ];
    assert_eq!(ids_by_branch(&runner.entries()), both);
    assert_eq!(ids_by_branch(&hub.entries().await), both);

    // The run finishes there: the hub has it landed, under the same id.
    runner.with(|state| {
        let merged = RunOutcome::Merged {
            merged: "m1".to_string(),
            note: "landed".to_string(),
            pr: None,
        };
        state.finish(&EntryId::new("q15"), merged, Utc::now());
    });
    link.poll(10).await;
    let landed = hub.entries().await;
    let q15 = landed.iter().find(|e| e.id.as_str() == "q15").unwrap();
    assert_eq!(q15.status, MergeStatus::Merged);
}

#[tokio::test]
async fn the_runners_live_feed_reaches_the_hubs_under_its_ids_and_wakes_the_poll() {
    let (_dir, hub, runner, link) = linked().await;
    let queued = link.forward(push("aura/x", "x1")).await.unwrap();
    assert_eq!(
        queued.id().as_str(),
        "q15",
        "the agent hears the runner's id"
    );
    let (send, events) = tokio::sync::mpsc::channel(8);
    runner.live.lock().unwrap().push(events);
    let (_, mut heard) = hub.feed().subscribe();
    let cancel = tokio_util::sync::CancellationToken::new();
    let following = link.follow_live(&cancel);
    let event = |kind| LiveEvent {
        id: EntryId::new("q15"),
        branch: "aura/x".to_string(),
        head: "x1".to_string(),
        at: Utc::now(),
        kind,
    };
    let checking = async {
        let woken = link.poll_now().notified();
        let build = LiveKind::Stage {
            stage: Stage::Build,
            said: "building".to_string(),
        };
        send.send(event(build.clone())).await.unwrap();
        woken.await;
        let got = heard.recv().await.unwrap();
        assert_eq!(
            (got.id.as_str(), got.kind),
            ("q15", build),
            "under the runner's id, which the hub's entry took"
        );
        let marks = hub.feed().marks(&EntryId::new("q15"));
        assert_eq!(marks.len(), 1, "the hub marks the step");
        cancel.cancel();
    };
    tokio::time::timeout(std::time::Duration::from_secs(10), async {
        tokio::join!(following, checking)
    })
    .await
    .expect("the event arrives and the poll wakes");
}

/// Line `n` of `aura/x`'s run, said `n` seconds after `start`.
fn line_of_x(start: chrono::DateTime<Utc>, n: i64) -> LiveEvent {
    LiveEvent {
        id: EntryId::new("q15"),
        branch: "aura/x".to_string(),
        head: "x1".to_string(),
        at: start + chrono::Duration::seconds(n),
        kind: LiveKind::Line {
            text: format!("line {n}"),
            tone: Tone::Plain,
        },
    }
}

/// The text of each line `events` hold, in order.
fn texts(events: Vec<LiveEvent>) -> Vec<String> {
    events
        .into_iter()
        .filter_map(|event| match event.kind {
            LiveKind::Line { text, .. } => Some(text),
            _ => None,
        })
        .collect()
}

#[tokio::test]
async fn a_live_feed_opened_again_puts_in_only_what_the_hub_lacks() {
    let (_dir, hub, runner, link) = linked().await;
    link.forward(push("aura/x", "x1")).await.unwrap();
    let start = Utc::now();
    // The first socket brings lines 1 and 2, then drops; the second
    // replays the runner's backlog (1 and 2) before line 3.
    let (first, first_events) = tokio::sync::mpsc::channel(8);
    let (second, second_events) = tokio::sync::mpsc::channel(8);
    runner.live.lock().unwrap().push(first_events);
    runner.live.lock().unwrap().push(second_events);
    for n in [1, 2] {
        first.send(line_of_x(start, n)).await.unwrap();
    }
    drop(first);
    for n in [1, 2, 3] {
        second.send(line_of_x(start, n)).await.unwrap();
    }
    let (_, mut heard) = hub.feed().subscribe();
    let cancel = tokio_util::sync::CancellationToken::new();
    let following = link.follow_live(&cancel);
    let checking = async {
        let mut got = Vec::new();
        while got.len() < 3 {
            got.extend(texts(vec![heard.recv().await.unwrap()]));
        }
        cancel.cancel();
        got
    };
    let (_, got) = tokio::time::timeout(std::time::Duration::from_secs(10), async {
        tokio::join!(following, checking)
    })
    .await
    .expect("the second socket is opened and read");
    assert_eq!(got, ["line 1", "line 2", "line 3"], "no replayed line");
    let kept = texts(hub.feed().subscribe().0);
    assert_eq!(kept, ["line 1", "line 2", "line 3"], "each line once");
}
