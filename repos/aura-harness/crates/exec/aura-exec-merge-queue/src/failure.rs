//! Reading a failed test check's output: which tests failed, and the
//! part of the output that shows why (each test's `---- <name> stdout
//! ----` block: its assertion, or its snapshot diff).
//!
//! Pure functions of the text, for libtest's output (`cargo test`) and
//! cargo-nextest's (`cargo nextest run`, which `scripts/queue-check.sh`
//! uses when it's installed). A test is named as libtest names it
//! (`module::test`) either way, so a test failing under both runners is
//! the same test. Other output gives no tests and the caller falls back to
//! its tail.

/// Most tests a failure lists.
const MAX_TESTS: usize = 20;
/// Most characters of excerpt kept.
const MAX_EXCERPT_CHARS: usize = 8_000;

/// The tests `output` says failed, in order, each once: libtest's
/// `test <name> ... FAILED` lines, and nextest's `FAIL [...] (n/m)
/// <binary> <name>` ones (a test that crashed prints no libtest line).
#[must_use]
pub fn failed_tests(output: &str) -> Vec<String> {
    let mut tests: Vec<String> = Vec::new();
    for line in output.lines() {
        let Some(name) = libtest_failure(line).or_else(|| nextest_failure(line)) else {
            continue;
        };
        if !name.is_empty() && !name.contains(' ') && !tests.iter().any(|t| t == name) {
            tests.push(name.to_string());
            if tests.len() == MAX_TESTS {
                break;
            }
        }
    }
    tests
}

/// libtest's `test <name> ... FAILED`: the test's name.
fn libtest_failure(line: &str) -> Option<&str> {
    let name = line
        .trim()
        .strip_prefix("test ")?
        .strip_suffix(" ... FAILED")?;
    Some(name.trim())
}

/// nextest's `FAIL [ 0.08s] ( 234/3186) <binary> <name>` (also `SIGSEGV`,
/// `TIMEOUT`, ... in place of `FAIL`): the test's name, without the
/// binary. Its summary's lines, without the `(n/m)` counter, read the
/// same.
fn nextest_failure(line: &str) -> Option<&str> {
    let (status, rest) = line.trim_start().split_once(' ')?;
    let failed =
        matches!(status, "FAIL" | "TIMEOUT" | "ABORT" | "LEAK-FAIL") || status.starts_with("SIG");
    if !failed {
        return None;
    }
    let (_, rest) = rest.trim_start().strip_prefix('[')?.split_once(']')?;
    let mut rest = rest.trim_start();
    if let Some(after) = rest.strip_prefix('(') {
        rest = after.split_once(')')?.1.trim_start();
    }
    let (_binary, name) = rest.split_once(' ')?;
    Some(name.trim())
}

/// Whose output a block of the log is.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Runner {
    /// libtest's `---- <name> stdout ----`, up to the next block or the
    /// list of failures
    Libtest,
    /// nextest's indented `stdout ───` and `stderr ───` under a test's
    /// `FAIL [...]` line, up to the next test's line or the summary; it
    /// holds the test's own libtest lines, which end nothing here
    Nextest,
}

/// The block `line` opens, for the test it names: libtest's or nextest's.
fn block_opened(line: &str) -> Option<(Runner, &str)> {
    if let Some(name) = line
        .trim()
        .strip_prefix("---- ")
        .and_then(|rest| rest.strip_suffix(" stdout ----"))
    {
        return Some((Runner::Libtest, name));
    }
    nextest_failure(line).map(|name| (Runner::Nextest, name))
}

/// Whether `line` ends a block of `runner`'s without opening another.
fn block_ended(line: &str, runner: Runner) -> bool {
    let trimmed = line.trim();
    match runner {
        Runner::Libtest => trimmed == "failures:" || trimmed.starts_with("test result:"),
        Runner::Nextest => {
            trimmed.starts_with("PASS [")
                || trimmed.starts_with("SKIP ")
                || trimmed.starts_with("Summary [")
                || trimmed.starts_with("Cancelling due to test failure")
                || trimmed.starts_with('─')
                || line.starts_with("warning: ")
                || line.starts_with("error: ")
        }
    }
}

/// The output of each of `tests` in `output`, joined: libtest's `---- <test>
/// stdout ----` blocks and nextest's blocks under each failure (see
/// [`Runner`]). `None` when there are none.
#[must_use]
pub fn test_excerpt(output: &str, tests: &[String]) -> Option<String> {
    let mut excerpt = String::new();
    let mut inside: Option<Runner> = None;
    let mut seen: Vec<&str> = Vec::new();
    for line in output.lines() {
        // Within a nextest block, only nextest's lines end it: the test's
        // own libtest lines are part of what it printed.
        let opened = match inside {
            Some(Runner::Nextest) => nextest_failure(line).map(|name| (Runner::Nextest, name)),
            _ => block_opened(line),
        };
        if let Some((runner, name)) = opened {
            // nextest names a failure twice, under the test and in the
            // summary; only the first has its output.
            let wanted = tests.iter().any(|test| test == name) && !seen.contains(&name);
            inside = wanted.then_some(runner);
            if wanted {
                seen.push(name);
                excerpt.push_str(line);
                excerpt.push('\n');
            }
            continue;
        }
        if inside.is_some_and(|runner| block_ended(line, runner)) {
            inside = None;
        }
        if inside.is_some() {
            excerpt.push_str(line);
            excerpt.push('\n');
        }
    }
    if excerpt.trim().is_empty() {
        return None;
    }
    let chars = excerpt.chars().count();
    Some(if chars > MAX_EXCERPT_CHARS {
        excerpt.chars().take(MAX_EXCERPT_CHARS).collect()
    } else {
        excerpt
    })
}

/// The command that runs only `tests` again, for a `cargo test` or
/// `cargo nextest run` command; `None` for any other command (such as
/// `scripts/queue-check.sh`), which is run again whole.
#[must_use]
pub fn rerun_command(command: &str, tests: &[String]) -> Option<String> {
    let words: Vec<&str> = command.split_whitespace().collect();
    let is_cargo = |word: &str| word.rsplit('/').next() == Some("cargo");
    let is_cargo_test = words
        .windows(2)
        .any(|pair| is_cargo(pair[0]) && pair[1] == "test");
    let is_nextest = words
        .windows(3)
        .any(|w| is_cargo(w[0]) && w[1] == "nextest" && w[2] == "run");
    let plain = !command.contains(['&', '|', ';', '>', '<', '`', '$', '\'', '"']);
    if !(is_cargo_test || is_nextest) || !plain || tests.is_empty() {
        return None;
    }
    let safe = tests.iter().all(|test| {
        test.bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"_:-.".contains(&b))
    });
    if !safe {
        return None;
    }
    if is_nextest {
        // nextest's filter for exactly these names; before any `--`, whose
        // words go to the test binaries.
        let filter: Vec<String> = tests.iter().map(|test| format!("test(={test})")).collect();
        let filter = format!("-E '{}'", filter.join(" or "));
        return Some(match command.split_once(" -- ") {
            Some((runner, rest)) => format!("{runner} {filter} -- {rest}"),
            None => format!("{command} {filter}"),
        });
    }
    let names = tests.join(" ");
    Some(if words.contains(&"--") {
        format!("{command} --exact {names}")
    } else {
        format!("{command} -- --exact {names}")
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// What `cargo test --workspace` printed when the CLI's help snapshot
    /// went stale on main (`8a1be374`), cut down.
    const STALE_SNAPSHOT: &str = "\
     Running tests/cli_golden.rs (target/debug/deps/cli_golden-1)

running 3 tests
test cli_golden_login ... ok
test cli_golden_top_level_help ... FAILED
test cli_golden_logout ... ok

failures:

---- cli_golden_top_level_help stdout ----
-old snapshot
+new results
────────────┬───────────────────────────────
    5     5 │   run        Run a task
          6 │+  changelog  Assemble the changelog fragments
────────────┴───────────────────────────────

thread 'cli_golden_top_level_help' panicked at tests/cli_golden.rs:40:5:
snapshot assertion for 'top_level_help' failed in line 40

failures:
    cli_golden_top_level_help

test result: FAILED. 2 passed; 1 failed; 0 ignored; 0 measured; 0 filtered out
";

    #[test]
    fn the_failing_tests_and_their_diff_are_read_from_cargo_output() {
        let tests = failed_tests(STALE_SNAPSHOT);
        assert_eq!(tests, vec!["cli_golden_top_level_help".to_string()]);
        let excerpt = test_excerpt(STALE_SNAPSHOT, &tests).unwrap_or_default();
        assert!(
            excerpt.starts_with("---- cli_golden_top_level_help stdout ----"),
            "{excerpt}"
        );
        assert!(excerpt.contains("+  changelog"), "{excerpt}");
        assert!(excerpt.contains("snapshot assertion"), "{excerpt}");
        assert!(!excerpt.contains("test result"), "{excerpt}");
    }

    #[test]
    fn output_without_libtest_lines_gives_no_tests() {
        assert!(failed_tests("npm ERR! Test failed.").is_empty());
        assert_eq!(test_excerpt("nothing here", &[]), None);
    }

    #[test]
    fn only_cargo_test_commands_rerun_just_the_failing_tests() {
        let tests = vec!["a::b".to_string(), "c".to_string()];
        assert_eq!(
            rerun_command("cargo test --workspace", &tests).as_deref(),
            Some("cargo test --workspace -- --exact a::b c")
        );
        assert_eq!(
            rerun_command("cargo test -p x -- --test-threads 2", &tests).as_deref(),
            Some("cargo test -p x -- --test-threads 2 --exact a::b c")
        );
        assert_eq!(
            rerun_command("./ci/cargo test", &tests).as_deref(),
            Some("./ci/cargo test -- --exact a::b c")
        );
        assert_eq!(rerun_command("npm test", &tests), None);
        assert_eq!(rerun_command("cargo test && rm -rf /", &tests), None);
        assert_eq!(rerun_command("cargo test", &["x; rm".to_string()]), None);
    }

    /// What `cargo nextest run` printed for two failing tests out of
    /// three, as the queue's check log holds it, cut down: each failure
    /// with its output under it (holding the test's own libtest lines),
    /// then a summary naming the failures again.
    const NEXTEST: &str = "\
    Starting 3 tests across 2 binaries
        PASS [   0.010s] (1/3) aura-ui-terminal app::tests::scrolls
        FAIL [   0.082s] (2/3) aura::it queue_check::a_base_it_cannot_read_runs_both_checks
  stdout \u{2500}\u{2500}\u{2500}

    running 1 test
    test queue_check::a_base_it_cannot_read_runs_both_checks ... FAILED

    failures:

    failures:
        queue_check::a_base_it_cannot_read_runs_both_checks

    test result: FAILED. 0 passed; 1 failed; 0 ignored

  stderr \u{2500}\u{2500}\u{2500}

    thread 'queue_check::a_base_it_cannot_read_runs_both_checks' panicked at tests/it/queue_check.rs:225:5:
    assertion `left == right` failed

     SIGSEGV [   0.150s] (3/3) aura-engine-cloud queue_runner::bench::tests::every_size
  stdout \u{2500}\u{2500}\u{2500}
    segfault here

\u{2500}\u{2500}\u{2500}\u{2500}\u{2500}\u{2500}
     Summary [   0.300s] 3 tests run: 1 passed, 2 failed, 0 skipped
        FAIL [   0.082s] aura::it queue_check::a_base_it_cannot_read_runs_both_checks
     SIGSEGV [   0.150s] aura-engine-cloud queue_runner::bench::tests::every_size
error: test run failed
";

    #[test]
    fn nextest_output_names_its_failing_tests_as_libtest_does() {
        assert_eq!(
            failed_tests(NEXTEST),
            [
                "queue_check::a_base_it_cannot_read_runs_both_checks",
                "queue_runner::bench::tests::every_size",
            ],
            "each once, a crash too"
        );
        let mixed = format!("{STALE_SNAPSHOT}\n{NEXTEST}");
        assert_eq!(failed_tests(&mixed).len(), 3);
    }

    #[test]
    fn a_nextest_excerpt_is_each_failures_own_output_once() {
        let tests = failed_tests(NEXTEST);
        let excerpt = test_excerpt(NEXTEST, &tests).unwrap();
        assert!(
            excerpt.contains("panicked at tests/it/queue_check.rs:225:5"),
            "{excerpt}"
        );
        assert!(excerpt.contains("segfault here"), "{excerpt}");
        assert!(
            !excerpt.contains("scrolls"),
            "a passing test's line: {excerpt}"
        );
        assert!(!excerpt.contains("Summary"), "{excerpt}");
        assert_eq!(
            excerpt.matches("FAIL [").count(),
            1,
            "not its summary line: {excerpt}"
        );
        let one = test_excerpt(NEXTEST, &tests[1..]).unwrap();
        assert!(!one.contains("panicked"), "only that test's: {one}");
    }

    #[test]
    fn a_nextest_command_reruns_just_the_failing_tests() {
        let tests = vec!["a::one".to_string(), "b::two".to_string()];
        assert_eq!(
            rerun_command("cargo nextest run --workspace", &tests).as_deref(),
            Some("cargo nextest run --workspace -E 'test(=a::one) or test(=b::two)'")
        );
        assert_eq!(
            rerun_command("cargo nextest run -p x -- --ignored", &tests).as_deref(),
            Some("cargo nextest run -p x -E 'test(=a::one) or test(=b::two)' -- --ignored")
        );
        assert_eq!(
            rerun_command("bash scripts/queue-check.sh test", &tests),
            None
        );
        assert_eq!(
            rerun_command("cargo nextest run -E 'x'", &tests),
            None,
            "quoted"
        );
    }
}
