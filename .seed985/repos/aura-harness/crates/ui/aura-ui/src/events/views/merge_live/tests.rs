use super::*;

/// The four steps, each with `usual` seconds, the first `ended` of them
/// ended and the next started at `open` when `open` is set.
fn stages(usual: [Option<i64>; 4], ended: usize, open: Option<i64>) -> Vec<StageView> {
    let names = ["merge", "build", "test", "land"];
    let mut at = 0;
    names
        .iter()
        .zip(usual)
        .enumerate()
        .map(|(n, (name, usual))| {
            let mut stage = StageView {
                stage: (*name).to_string(),
                usual,
                ..StageView::default()
            };
            if n < ended {
                stage.started = Some(at);
                at += usual.unwrap_or(60);
                stage.ended = Some(at);
                stage.passed = Some(true);
            } else if n == ended {
                stage.started = open;
            }
            stage
        })
        .collect()
}

fn running(stages: Vec<StageView>) -> MergeLiveView {
    MergeLiveView {
        id: "q1".to_string(),
        running: true,
        started: Some(0),
        stages,
        ..MergeLiveView::default()
    }
}

const USUAL: [Option<i64>; 4] = [Some(60), Some(300), Some(600), Some(40)];

#[test]
fn progress_counts_each_step_by_its_usual_time() {
    // Merge (60) done, build (300) half way at 210.
    let live = running(stages(USUAL, 1, Some(60)));
    let at = live.progress_at(210).unwrap();
    assert!((at.done - (60.0 + 150.0) / 1000.0).abs() < 1e-9, "{at:?}");
    assert_eq!(at.elapsed, 210);
    assert_eq!(at.left, Some(150 + 600 + 40));
    assert_eq!(at.stage.as_deref(), Some("build"));
    assert!(!at.over);
}

#[test]
fn a_step_past_its_usual_time_stops_short_and_has_no_time_left() {
    let live = running(stages(USUAL, 1, Some(60)));
    let at = live.progress_at(60 + 900).unwrap();
    assert!(
        (at.done - (60.0 + 0.95 * 300.0) / 1000.0).abs() < 1e-9,
        "{at:?}"
    );
    assert!(at.over);
    assert_eq!(at.left, None);
}

#[test]
fn the_test_step_counts_its_tests_when_it_can() {
    let mut live = running(stages(USUAL, 2, Some(360)));
    live.tests = Some((300, 1200));
    let at = live.progress_at(400).unwrap();
    assert!(
        (at.done - (360.0 + 0.25 * 600.0) / 1000.0).abs() < 1e-9,
        "{at:?}"
    );
    assert_eq!(at.left, Some(600 - 40 + 40), "time left still by the clock");
}

#[test]
fn without_usual_times_each_step_weighs_the_same_and_nothing_is_left_to_say() {
    let live = running(stages([None; 4], 2, Some(400)));
    let at = live.progress_at(500).unwrap();
    assert!((at.done - 2.5 / 4.0).abs() < 1e-9, "{at:?}");
    assert_eq!(at.left, None);
    assert!(!at.over);
}

#[test]
fn a_waiting_entry_has_no_progress_and_a_feed_keeps_its_newest_lines() {
    let mut live = MergeLiveView {
        place: Some(2),
        ..MergeLiveView::default()
    };
    assert_eq!(live.progress_at(10), None);
    for n in 0..FEED_LINES + 3 {
        live.push_line(FeedLineView {
            at: 0,
            text: format!("line {n}"),
            tone: FeedTone::Plain,
            stage: None,
        });
    }
    assert_eq!(live.lines.len(), FEED_LINES);
    assert_eq!(live.lines[0].text, "line 3");
}

#[test]
fn a_line_taken_in_belongs_to_the_step_under_way() {
    let mut live = running(stages(USUAL, 1, Some(60)));
    live.apply(LiveUpdate::Line(FeedLineView {
        at: 70,
        text: "harness: building".to_string(),
        ..FeedLineView::default()
    }));
    live.apply(LiveUpdate::Status("compiling serde".to_string()));
    live.apply(LiveUpdate::Tests(1, 2));
    assert_eq!(live.lines[0].stage.as_deref(), Some("build"));
    assert_eq!(live.status.as_deref(), Some("compiling serde"));
    assert_eq!(live.tests, Some((1, 2)));
}

#[test]
fn a_run_that_says_nothing_reads_quiet_then_stuck() {
    let mut live = running(stages(USUAL, 1, Some(60)));
    assert_eq!(
        live.quiet_at(QUIET_AFTER - 1),
        None,
        "counted from its start"
    );
    let quiet = live.quiet_at(QUIET_AFTER).unwrap();
    assert!(!quiet.stuck);
    assert_eq!(quiet.label(), "quiet 3 min");
    let stuck = live.quiet_at(STUCK_AFTER + 120).unwrap();
    assert!(stuck.stuck);
    assert_eq!(stuck.label(), "no word for 12 min");

    live.apply_at(LiveUpdate::Status("compiling serde".to_string()), 1_000);
    assert_eq!(live.heard, Some(1_000));
    assert_eq!(live.quiet_at(1_000 + QUIET_AFTER - 1), None, "it spoke up");
    live.apply_at(LiveUpdate::Tests(1, 2), 900);
    assert_eq!(live.heard, Some(1_000), "never goes back");
}

#[test]
fn silence_no_heartbeat_explains_is_stuck_only_past_half_again_the_steps_usual_time() {
    // Merge and build done by 360; test (usually 600) under way since.
    let live = running(stages(USUAL, 2, Some(360)));
    let on_time = live.quiet_at(360 + 900).unwrap();
    assert!(on_time.secs >= STUCK_AFTER);
    assert!(!on_time.stuck, "21 min silent, 15 of a usual 10 min test");
    assert_eq!(on_time.label(), "quiet 21 min");
    let late = live.quiet_at(360 + 901).unwrap();
    assert!(late.stuck);
    assert_eq!(late.label(), "no word for 21 min");

    let unknown = running(stages([None; 4], 2, Some(360)));
    assert!(!unknown.on_time_at(361), "no usual time: nothing to go by");
}

#[test]
fn a_waiting_merge_or_one_with_no_start_is_never_quiet() {
    let mut waiting = running(Vec::new());
    waiting.running = false;
    assert_eq!(waiting.quiet_at(STUCK_AFTER * 2), None);
    let mut unknown = running(Vec::new());
    unknown.started = None;
    assert_eq!(unknown.quiet_at(STUCK_AFTER * 2), None);
}
