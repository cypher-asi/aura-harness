#![allow(clippy::unwrap_used)]

use super::*;

/// Every line of `log` read at once, then what was left to flush.
fn read_all(log: &str) -> Vec<Said> {
    let mut parser = Parser::default();
    let start = Instant::now();
    let mut said = Vec::new();
    for line in log.lines() {
        said.extend(parser.read(line, start));
    }
    said.extend(parser.flush());
    said
}

fn line(text: &str) -> Said {
    Said::Line(text.to_string(), Tone::Plain)
}

#[test]
fn the_scripts_own_lines_are_said_plainly() {
    let cases = [
        (
            "queue-check: harness: cargo nextest run --no-tests=pass -p aura-app",
            line("harness: testing with nextest"),
        ),
        (
            "queue-check: aura-db: cargo build --manifest-path repos/aura-db/Cargo.toml",
            line("aura-db: building"),
        ),
        (
            "queue-check: harness: cargo test --doc -p x",
            line("harness: running doctests"),
        ),
        (
            "queue-check: postgres: postgres:17 with docker on 127.0.0.1:5433",
            line("postgres: postgres:17 with docker on 127.0.0.1:5433"),
        ),
        (
            "queue-check: note: postgres: aura-db's live tests ran on postgres:17",
            line("postgres: aura-db's live tests ran on postgres:17"),
        ),
        (
            "error[E0425]: cannot find value `x` in this scope",
            Said::Line(
                "error[E0425]: cannot find value `x` in this scope".to_string(),
                Tone::Bad,
            ),
        ),
    ];
    for (text, want) in cases {
        assert_eq!(read_all(text), [want], "{text}");
    }
}

#[test]
fn nextest_counts_its_tests_and_names_each_failure_once() {
    let log = "\
    Finished `test` profile [unoptimized] target(s) in 0.30s
    Starting 3 tests across 2 binaries
        PASS [   0.004s] aura-ui tests::one
        FAIL [   0.010s] aura-ui tests::two
        PASS [   0.002s] aura-app tests::three
------------
     Summary [   0.050s] 3 tests run: 2 passed, 1 failed, 0 skipped
        FAIL [   0.010s] aura-ui tests::two";
    let said = read_all(log);
    assert_eq!(
        said,
        [
            line("running 3 tests"),
            Said::Tests(0, 3),
            Said::Line("FAIL: aura-ui tests::two".to_string(), Tone::Bad),
            Said::Line(
                "Summary [   0.050s] 3 tests run: 2 passed, 1 failed, 0 skipped".to_string(),
                Tone::Bad
            ),
            Said::Tests(3, 3),
        ]
    );
}

#[test]
fn a_plain_cargo_test_says_its_binary_tests_run_and_failures() {
    let log = "\
     Running unittests src/lib.rs (/w/target/debug/deps/aura_ui_terminal-1f2e3d)

running 3 tests
test renderer::tests::one ... ok
test renderer::tests::two ... FAILED
test renderer::tests::three has been running for over 60 seconds
test renderer::tests::three ... ok

failures:

test result: FAILED. 2 passed; 1 failed; 0 ignored; 0 measured; 0 filtered out
error: test failed, to rerun pass `-p aura-ui-terminal --lib`";
    let said = read_all(log);
    let bad = |text: &str| Said::Line(text.to_string(), Tone::Bad);
    assert_eq!(
        said,
        [
            Said::Status("testing aura_ui_terminal: 0 tests run".to_string()),
            bad("FAILED: renderer::tests::two"),
            line("renderer::tests::three: running for over 60 s"),
            bad("test result: FAILED. 2 passed; 1 failed; 0 ignored; 0 measured; 0 filtered out"),
            bad("error: test failed, to rerun pass `-p aura-ui-terminal --lib`"),
            Said::Status("testing aura_ui_terminal: 3 tests run".to_string()),
        ]
    );
}

#[test]
fn a_plain_cargo_tests_status_goes_out_as_its_tests_run() {
    let mut parser = Parser::default();
    let start = Instant::now();
    parser.read(
        "     Running tests/it/main.rs (target/debug/deps/it-0a1b)",
        start,
    );
    let later = start + Duration::from_millis(1_100);
    assert!(
        parser.read("test a ... ok", start).is_empty(),
        "within a second"
    );
    assert_eq!(
        parser.read("test b ... ok", later),
        [Said::Status("testing it: 2 tests run".to_string())]
    );
}

#[test]
fn a_status_goes_out_at_most_once_a_second_and_the_last_at_the_end() {
    let mut parser = Parser::default();
    let start = Instant::now();
    let first = parser.read("   Compiling serde v1.0.228", start);
    assert_eq!(first, [Said::Status("compiling serde".to_string())]);
    let soon = start + Duration::from_millis(300);
    assert!(parser.read("   Compiling tokio v1.48.0", soon).is_empty());
    assert!(parser
        .read("   Compiling aura-app v0.1.0 (/x)", soon)
        .is_empty());
    let later = start + Duration::from_millis(1100);
    assert_eq!(
        parser.read("unrelated", later),
        [Said::Status("compiling aura-app".to_string())]
    );
    parser.read("   Compiling aura-node v0.1.0", later);
    assert_eq!(
        parser.flush(),
        [Said::Status("compiling aura-node".to_string())]
    );
}

#[test]
fn a_long_line_is_cut() {
    let long = format!("queue-check: note: {}", "x".repeat(400));
    let said = read_all(&long);
    let [Said::Line(text, _)] = said.as_slice() else {
        panic!("one line: {said:?}");
    };
    assert_eq!(text.chars().count(), LINE_CHARS + 1);
    assert!(text.ends_with('…'));
}

#[test]
fn the_heartbeat_counts_crates_compiled_tests_finished_and_slow_tests() {
    let mut parser = Parser::default();
    let start = Instant::now();
    let log = "   Compiling serde v1.0.0\n   Compiling aura v0.1.0\n\
               Starting 3 tests across 1 binary\n\
               PASS [   0.012s] aura tests::one\n\
               Running unittests src/lib.rs (target/debug/deps/aura_ui-1a2b3c4d5e6f7a8b)\n\
               test tests::two ... ok\n\
               test tests::waits has been running for over 60 seconds\n\
               test tests::stalls has been running for over 60 seconds\n\
               test tests::waits ... ok\n";
    for line in log.lines() {
        parser.read(line, start);
    }
    let counts = parser.counts();
    assert_eq!(counts.compiled, 2);
    assert_eq!(counts.finished, 3);
    assert_eq!(counts.slow, [("tests::stalls".to_string(), start)]);
    parser.read("test result: ok. 2 passed; 0 failed", start);
    assert!(parser.counts().slow.is_empty(), "its binary ended");
}

#[tokio::test]
async fn a_growing_log_is_followed_into_the_feed_and_a_replaced_one_from_its_start() {
    let dir = tempfile::tempdir().unwrap();
    let log = dir.path().join("check.log");
    let feed = Feed::new();
    let entry = crate::live::tests::entry("q1", "aura/x");
    feed.begin(std::slice::from_ref(&entry));
    let (_, mut rx) = feed.subscribe();
    let tail = LogTail::follow(log.clone(), feed.clone(), CheckWatch::new("check"));
    tokio::fs::write(&log, "queue-check: harness: cargo build -p x\n")
        .await
        .unwrap();
    let first = rx.recv().await.unwrap();
    assert_eq!(
        first.kind,
        crate::LiveKind::Line {
            text: "harness: building".to_string(),
            tone: Tone::Plain
        }
    );
    // The next check replaces the log with a shorter one.
    tokio::fs::write(&log, "queue-check: note: ok\n")
        .await
        .unwrap();
    tail.finish().await;
    let next = rx.recv().await.unwrap();
    assert_eq!(
        next.kind,
        crate::LiveKind::Line {
            text: "ok".to_string(),
            tone: Tone::Plain
        }
    );
}
