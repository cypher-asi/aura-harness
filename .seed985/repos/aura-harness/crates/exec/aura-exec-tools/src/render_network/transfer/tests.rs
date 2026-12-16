//! The transfers table: caps, how a transfer ends, and who is told.

use super::*;
use std::sync::Mutex as StdMutex;

#[derive(Default)]
struct Told(StdMutex<Vec<TransferEnd>>);

impl TransferNotifier for Told {
    fn ended(&self, end: &TransferEnd) {
        self.0.lock().unwrap().push(end.clone());
    }
}

fn table(caps: TransferCaps) -> (Arc<Transfers>, Arc<Told>) {
    let transfers = Arc::new(Transfers::with_parts(TransferParts {
        mover: Arc::new(MemoryMover::new()),
        disk: Arc::new(FixedSpace(None)),
        times: TransferTimes::default(),
        caps,
    }));
    let told = Arc::new(Told::default());
    transfers.set_notifier(Arc::clone(&told) as Arc<dyn TransferNotifier>);
    (transfers, told)
}

#[test]
fn at_most_two_per_agent_and_four_in_all_run_at_once() {
    let (transfers, _) = table(TransferCaps::default());
    let begin =
        |agent: &str| transfers.begin(agent, TransferKind::Upload, "shot.zip", (Some(1), None));
    let a1 = begin("a").unwrap();
    let _a2 = begin("a").unwrap();
    assert!(begin("a").unwrap_err().contains("for this agent"));
    let _b1 = begin("b").unwrap();
    let _b2 = begin("b").unwrap();
    assert!(begin("c").unwrap_err().contains("on this machine"));
    a1.finish("done".to_string(), serde_json::json!({}));
    assert!(begin("c").is_ok(), "a finished transfer frees its place");
}

#[test]
fn each_end_is_told_once_and_shown_to_its_agent_only() {
    let (transfers, told) = table(TransferCaps::default());
    let up = transfers
        .begin("a", TransferKind::Upload, "shot.zip", (Some(10), Some(1)))
        .unwrap();
    up.progress().add_bytes(10);
    up.progress().file_done();
    up.finish("uploaded".to_string(), serde_json::json!({"scene": "s"}));
    let down = transfers
        .begin("a", TransferKind::Download, "job j", (None, None))
        .unwrap();
    down.fail("the link expired".to_string());

    let views = transfers.of_agent("a");
    assert_eq!(views.len(), 2);
    assert_eq!(views[0].state, TransferState::Failed, "newest first");
    assert_eq!(views[1].state, TransferState::Done);
    assert_eq!((views[1].bytes_done, views[1].parts_done), (10, 1));
    assert_eq!(views[1].result, Some(serde_json::json!({"scene": "s"})));
    assert!(transfers.of_agent("b").is_empty());

    let told = told.0.lock().unwrap();
    let outcomes: Vec<(bool, &str)> = told.iter().map(|e| (e.ok, e.summary.as_str())).collect();
    assert_eq!(outcomes, [(true, "uploaded"), (false, "the link expired")]);
}

#[test]
fn a_dropped_transfer_fails_and_an_abandoned_one_leaves_no_trace() {
    let (transfers, told) = table(TransferCaps::default());
    drop(
        transfers
            .begin("a", TransferKind::Upload, "x", (None, None))
            .unwrap(),
    );
    let views = transfers.of_agent("a");
    assert_eq!(views[0].state, TransferState::Failed);
    assert_eq!(
        views[0].summary.as_deref(),
        Some("stopped before it finished")
    );

    transfers
        .begin("a", TransferKind::Upload, "y", (None, None))
        .unwrap()
        .abandon();
    assert_eq!(transfers.of_agent("a").len(), 1);
    assert_eq!(told.0.lock().unwrap().len(), 1, "abandoning tells no one");
}

#[test]
fn old_finished_transfers_are_forgotten() {
    let (transfers, _) = table(TransferCaps {
        per_agent: 1,
        total: 1,
    });
    for _ in 0..KEEP_FINISHED + 5 {
        transfers
            .begin("a", TransferKind::Upload, "x", (None, None))
            .unwrap()
            .fail("no".to_string());
    }
    assert_eq!(transfers.of_agent("a").len(), KEEP_FINISHED);
}

#[test]
fn progress_taken_back_never_goes_below_zero() {
    let progress = Progress::default();
    progress.add_bytes(5);
    progress.take_back(8);
    assert_eq!(progress.bytes(), 0);
}
