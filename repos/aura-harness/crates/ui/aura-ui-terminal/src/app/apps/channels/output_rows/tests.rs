//! Following a growing run without measuring it all again.

use super::*;
use crate::events::{MergeRunnerLogs, RunOutput, RUN_LINES};
use std::cell::Cell;

fn key(generation: u64, width: usize) -> RowsKey {
    RowsKey {
        channel_id: "c1".to_string(),
        entry_id: "q3".to_string(),
        generation,
        width,
    }
}

fn lines(from: usize, count: usize) -> String {
    // Every third line takes two rows.
    (from..from + count)
        .map(|n| {
            if n % 3 == 0 {
                format!("long {n}\n")
            } else {
                format!("{n}\n")
            }
        })
        .collect()
}

fn rows_of(line: &str) -> usize {
    if line.starts_with("long") {
        2
    } else {
        1
    }
}

fn push(logs: &mut MergeRunnerLogs, text: String) {
    let output = RunOutput {
        attempt: 1,
        text,
        ..RunOutput::default()
    };
    logs.apply("q3", output);
}

fn run(logs: &MergeRunnerLogs) -> &RunOutputView {
    logs.run("q3").unwrap_or_else(|| panic!("no run"))
}

/// Sync `rows` with a measure that counts its calls; the calls.
fn sync(rows: &mut OutputRows, key: &RowsKey, run: &RunOutputView) -> usize {
    let calls = Cell::new(0);
    let measured = rows.sync(key, run, |line| {
        calls.set(calls.get() + 1);
        rows_of(line)
    });
    assert_eq!(measured, calls.get());
    calls.get()
}

/// The counts `rows` answer, worked out the slow way.
fn assert_counts(rows: &OutputRows, run: &RunOutputView) {
    let each: Vec<usize> = run.lines.iter().map(|line| rows_of(line)).collect();
    assert_eq!(rows.rows_before(usize::MAX), each.iter().sum::<usize>());
    for at in [
        0,
        1,
        each.len() / 2,
        each.len().saturating_sub(1),
        each.len(),
    ] {
        assert_eq!(
            rows.rows_before(at),
            each[..at.min(each.len())].iter().sum::<usize>()
        );
        assert_eq!(rows.rows(at), each.get(at).copied().unwrap_or(0));
    }
}

#[test]
fn new_output_measures_only_the_lines_it_added() {
    let mut logs = MergeRunnerLogs::default();
    push(&mut logs, lines(0, 1000));
    let mut rows = OutputRows::default();
    let at = key(run(&logs).generation, 80);
    assert_eq!(sync(&mut rows, &at, run(&logs)), 1000);
    assert_counts(&rows, run(&logs));

    assert_eq!(
        sync(&mut rows, &at, run(&logs)),
        0,
        "nothing new, nothing measured"
    );
    push(&mut logs, lines(1000, 10));
    assert_eq!(sync(&mut rows, &at, run(&logs)), 10);
    assert_counts(&rows, run(&logs));

    // An unfinished line is not counted until it ends.
    push(&mut logs, "half".to_string());
    assert_eq!(sync(&mut rows, &at, run(&logs)), 0);
    push(&mut logs, " done\n".to_string());
    assert_eq!(sync(&mut rows, &at, run(&logs)), 1);
    assert_counts(&rows, run(&logs));
}

#[test]
fn lines_dropped_at_the_cap_cost_nothing_and_leave_the_counts_right() {
    let mut logs = MergeRunnerLogs::default();
    push(&mut logs, lines(0, RUN_LINES));
    let mut rows = OutputRows::default();
    let at = key(run(&logs).generation, 80);
    assert_eq!(sync(&mut rows, &at, run(&logs)), RUN_LINES);

    push(&mut logs, lines(RUN_LINES, 25));
    assert_eq!(run(&logs).dropped, 25);
    assert_eq!(sync(&mut rows, &at, run(&logs)), 25, "only the new lines");
    assert_counts(&rows, run(&logs));

    // More dropped at once than were counted: counted again from the run.
    push(&mut logs, lines(RUN_LINES + 25, RUN_LINES + 5));
    assert_eq!(sync(&mut rows, &at, run(&logs)), RUN_LINES);
    assert_counts(&rows, run(&logs));
}

#[test]
fn a_new_width_or_generation_measures_again() {
    let mut logs = MergeRunnerLogs::default();
    push(&mut logs, lines(0, 100));
    let mut rows = OutputRows::default();
    let generation = run(&logs).generation;
    assert_eq!(sync(&mut rows, &key(generation, 80), run(&logs)), 100);
    assert_eq!(sync(&mut rows, &key(generation, 120), run(&logs)), 100);

    let restart = RunOutput {
        attempt: 1,
        text: lines(0, 40),
        restart: true,
        ..RunOutput::default()
    };
    logs.apply("q3", restart);
    let generation = run(&logs).generation;
    assert_eq!(sync(&mut rows, &key(generation, 120), run(&logs)), 40);
    assert_counts(&rows, run(&logs));
}
