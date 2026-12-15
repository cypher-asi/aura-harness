//! libtest's own lines, as a plain `cargo test` prints them (the queue's
//! check falls back to it where cargo-nextest isn't installed). Without
//! them a test step of many minutes said nothing to the feed, and a
//! working run read as stuck (r110 on 2026-12-06).
//!
//! libtest prints no total up front, only each binary's own, so what it
//! says goes into the status (`testing aura_ui_terminal: 812 tests run`),
//! not into the test count the progress bar weighs.

/// What a line of libtest's output says.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Libtest<'a> {
    /// `Running unittests src/lib.rs (…/deps/aura_ui_terminal-1a2b)` or
    /// `Doc-tests aura_ui_terminal`: the binary whose tests run now
    Binary(String),
    /// `test name ... ok`: a test ran, and whether it failed
    Ran {
        /// The test's name
        name: &'a str,
        /// It ended `FAILED`
        failed: bool,
    },
    /// `test name has been running for over 60 seconds`
    Slow(&'a str),
    /// `test result: ok. 36 passed; …`: a binary's tests ended
    Result {
        /// It says `FAILED`
        failed: bool,
    },
}

/// What libtest's `trimmed` line says; `None` for any other line.
pub(super) fn libtest_line(trimmed: &str) -> Option<Libtest<'_>> {
    if let Some(rest) = trimmed.strip_prefix("test result: ") {
        return Some(Libtest::Result {
            failed: rest.starts_with("FAILED"),
        });
    }
    if let Some(rest) = trimmed.strip_prefix("Running ") {
        return running_binary(rest).map(Libtest::Binary);
    }
    if let Some(name) = trimmed.strip_prefix("Doc-tests ") {
        return Some(Libtest::Binary(name.trim().to_string()));
    }
    let rest = trimmed.strip_prefix("test ")?;
    if let Some(name) = rest.strip_suffix(" has been running for over 60 seconds") {
        return Some(Libtest::Slow(name));
    }
    let (name, verdict) = rest.rsplit_once(" ... ")?;
    let failed = verdict.starts_with("FAILED");
    (failed || verdict.starts_with("ok") || verdict.starts_with("ignored"))
        .then_some(Libtest::Ran { name, failed })
}

/// The binary cargo's `Running <source> (<binary>)` names: the binary's
/// file name without its hash, else the source. `None` for cargo's
/// verbose ``Running `rustc …` ``, which runs no tests.
fn running_binary(rest: &str) -> Option<String> {
    if rest.starts_with('`') {
        return None;
    }
    let Some((source, binary)) = rest
        .strip_suffix(')')
        .and_then(|rest| rest.rsplit_once(" ("))
    else {
        return Some(rest.trim().to_string());
    };
    let file = binary.rsplit(['/', '\\']).next().unwrap_or(binary);
    let file = file.strip_suffix(".exe").unwrap_or(file);
    let stem = match file.rsplit_once('-') {
        Some((stem, hash)) if hash.chars().all(|c| c.is_ascii_hexdigit()) => stem,
        _ => file,
    };
    Some(if stem.is_empty() { source } else { stem }.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn binary(name: &str) -> Libtest<'static> {
        Libtest::Binary(name.to_string())
    }

    const fn ran(name: &str, failed: bool) -> Libtest<'_> {
        Libtest::Ran { name, failed }
    }

    #[test]
    fn the_binary_under_test_is_named_without_its_hash() {
        let cases = [
            (
                "Running unittests src/lib.rs (/w/target/debug/deps/aura_ui_terminal-1f2e3d4c5b6a7980)",
                Some(binary("aura_ui_terminal")),
            ),
            (
                "Running tests/it/main.rs (target/debug/deps/it-0a1b2c)",
                Some(binary("it")),
            ),
            ("Running benches/x.rs", Some(binary("benches/x.rs"))),
            ("Doc-tests aura_core_types", Some(binary("aura_core_types"))),
            ("Running `rustc --crate-name x`", None),
        ];
        for (line, want) in cases {
            assert_eq!(libtest_line(line), want, "{line}");
        }
    }

    #[test]
    fn each_test_its_slowness_and_each_result_are_read_and_other_lines_left() {
        let cases = [
            (
                "test renderer::tests::a ... ok",
                Some(ran("renderer::tests::a", false)),
            ),
            ("test b ... FAILED", Some(ran("b", true))),
            (
                "test c ... ignored, needs a database",
                Some(ran("c", false)),
            ),
            (
                "test src/lib.rs - f (line 3) ... ok",
                Some(ran("src/lib.rs - f (line 3)", false)),
            ),
            (
                "test d has been running for over 60 seconds",
                Some(Libtest::Slow("d")),
            ),
            (
                "test result: FAILED. 27 passed; 9 failed; 0 ignored",
                Some(Libtest::Result { failed: true }),
            ),
            (
                "test result: ok. 36 passed; 0 failed",
                Some(Libtest::Result { failed: false }),
            ),
            ("running 36 tests", None),
            ("PASS [   0.004s] aura-ui tests::one", None),
        ];
        for (line, want) in cases {
            assert_eq!(libtest_line(line), want, "{line}");
        }
    }
}
