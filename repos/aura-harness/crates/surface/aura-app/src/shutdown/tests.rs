use super::*;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

/// A piece that ends after `secs` seconds.
fn sleeps(name: &'static str, secs: u64) -> Piece<'static> {
    (
        name,
        Box::pin(tokio::time::sleep(Duration::from_secs(secs))),
    )
}

#[tokio::test(start_paused = true)]
async fn pieces_stop_together_not_one_after_another() {
    let started = tokio::time::Instant::now();
    let deadline = started + Duration::from_secs(10);

    let stopped = stop_together(
        deadline,
        vec![sleeps("turns", 1), sleeps("saves", 1), sleeps("queue", 1)],
    )
    .await;

    let took = started.elapsed();
    assert!(took >= Duration::from_secs(1), "{took:?}");
    assert!(took < Duration::from_secs(2), "ran in turn: {took:?}");
    assert_eq!(stopped.ended.len(), 3);
    assert!(stopped.unfinished.is_empty());
}

#[tokio::test(start_paused = true)]
async fn a_hung_piece_is_cut_at_the_deadline_and_named() {
    let started = tokio::time::Instant::now();
    let deadline = started + Duration::from_secs(2);
    let hung: Piece<'static> = ("traces", Box::pin(std::future::pending::<()>()));

    let stopped = stop_together(deadline, vec![sleeps("saves", 1), hung]).await;

    assert_eq!(started.elapsed(), Duration::from_secs(2));
    assert_eq!(stopped.unfinished, vec!["traces"]);
    assert_eq!(stopped.ended.len(), 1);
    assert_eq!(stopped.ended[0].0, "saves");
}

#[test]
fn the_quit_limit_fires_once_its_time_passes() {
    let (fired, heard) = mpsc::channel();
    let _limit = QuitLimit::arm_with(Duration::from_millis(20), move || {
        let _ = fired.send(());
    });

    assert!(
        heard.recv_timeout(Duration::from_secs(10)).is_ok(),
        "the limit fired"
    );
}

#[test]
fn a_disarmed_quit_limit_never_fires() {
    let fired = Arc::new(AtomicBool::new(false));
    let flag = Arc::clone(&fired);
    let limit = QuitLimit::arm_with(Duration::from_secs(3600), move || {
        flag.store(true, Ordering::SeqCst);
    });
    let disarming = Instant::now();

    // Joins the watcher, which wakes at once on the closed channel.
    drop(limit);

    assert!(disarming.elapsed() < Duration::from_secs(10));
    assert!(!fired.load(Ordering::SeqCst));
}

#[test]
fn steps_are_kept_in_order() {
    let mut steps = Steps::start("test");
    steps.mark("first");
    steps.record("alongside", Duration::from_millis(7));
    steps.mark("second");

    let names: Vec<_> = steps.steps().iter().map(|(name, _)| *name).collect();
    assert_eq!(names, ["first", "alongside", "second"]);
    assert_eq!(steps.steps()[1].1, Duration::from_millis(7));
}
