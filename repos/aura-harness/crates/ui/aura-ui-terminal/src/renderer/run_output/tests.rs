//! How output lines read: their tiers, shortened paths and compact step
//! headers.

use super::*;

use Tier::{Failure, Primary, Secondary};

/// `text`'s pieces as their text and tier.
fn read(text: &str) -> Vec<(&str, Tier)> {
    tiers(text)
        .into_iter()
        .map(|(range, tier)| (&text[range], tier))
        .collect()
}

/// Each line of `cases` reads as its pieces.
fn check(cases: &[(&str, Vec<(&str, Tier)>)]) {
    for (text, want) in cases {
        assert_eq!(&read(text), want, "{text:?}");
    }
}

#[test]
fn step_headers_and_errors_read_by_what_they_say() {
    check(&[
        (
            "▸ build · bash .aura/queue-check.sh build · 21:29:36",
            vec![
                ("▸ build", Primary),
                (" · bash .aura/queue-check.sh build · 21:29:36", Secondary),
            ],
        ),
        (
            "▸ landed · 21:40:02",
            vec![("▸ landed", Primary), (" · 21:40:02", Secondary)],
        ),
        (
            "▸ did not land · 21:40:02",
            vec![("▸ did not land · 21:40:02", Failure)],
        ),
        (
            "error[E0425]: cannot find value `x` in this scope",
            vec![("error[E0425]: cannot find value `x` in this scope", Failure)],
        ),
        (
            "error: could not compile `aura`",
            vec![("error: could not compile `aura`", Failure)],
        ),
        (
            "test lexer::tokens ... FAILED",
            vec![("test lexer::tokens ... FAILED", Failure)],
        ),
        (
            "thread 'tokens' panicked at src/lexer.rs:40:5:",
            vec![("thread 'tokens' panicked at src/lexer.rs:40:5:", Failure)],
        ),
        (
            "warning: unused import",
            vec![("warning: unused import", Primary)],
        ),
    ]);
}

#[test]
fn test_lines_read_the_test_and_its_result() {
    check(&[
        (
            "test lexer::tokens ... ok",
            vec![
                ("test ", Secondary),
                ("lexer::tokens", Primary),
                (" ... ok", Secondary),
            ],
        ),
        (
            "test result: ok. 44 passed; 0 failed; 0 ignored",
            vec![("test result: ok. 44 passed; 0 failed; 0 ignored", Primary)],
        ),
        (
            "test result: FAILED. 2 passed; 1 failed; 0 ignored",
            vec![(
                "test result: FAILED. 2 passed; 1 failed; 0 ignored",
                Failure,
            )],
        ),
        ("running 2115 tests", vec![("running 2115 tests", Primary)]),
    ]);
}

#[test]
fn nextest_lines_read_the_test_and_its_verdict() {
    check(&[
        (
            "        PASS [   0.004s] (12/2115) aura-ui events::tests::x",
            vec![
                ("PASS [   0.004s] (12/2115)", Secondary),
                (" aura-ui events::tests::x", Primary),
            ],
        ),
        (
            "        FAIL [   0.010s] (1/3) aura-ui tests::two",
            vec![("FAIL [   0.010s] (1/3) aura-ui tests::two", Failure)],
        ),
        (
            "FAIL: aura-ui tests::two",
            vec![("FAIL: aura-ui tests::two", Failure)],
        ),
        (
            "     SIGSEGV [   0.010s] aura-ui tests::two",
            vec![("SIGSEGV [   0.010s] aura-ui tests::two", Failure)],
        ),
        (
            "     Summary [   0.050s] 3 tests run: 2 passed, 1 failed, 0 skipped",
            vec![(
                "Summary [   0.050s] 3 tests run: 2 passed, 1 failed, 0 skipped",
                Failure,
            )],
        ),
        (
            "     Summary [   0.050s] 3 tests run: 3 passed, 0 failed, 0 skipped",
            vec![(
                "Summary [   0.050s] 3 tests run: 3 passed, 0 failed, 0 skipped",
                Primary,
            )],
        ),
    ]);
}

#[test]
fn build_lines_put_the_crate_and_the_command_first() {
    check(&[
        (
            "   Compiling aura-exec-merge-queue v0.1.0 (repos/aura-harness/crates/x)",
            vec![
                ("Compiling", Secondary),
                (" aura-exec-merge-queue", Primary),
                (" v0.1.0 (repos/aura-harness/crates/x)", Secondary),
            ],
        ),
        (
            "queue-check: harness: cargo build --lib --bins -p aura -p aura-agent",
            vec![
                ("queue-check: ", Secondary),
                ("harness: cargo build", Primary),
                (" --lib --bins -p aura -p aura-agent", Secondary),
            ],
        ),
        (
            "merged with 4fa14ce3 at 21:29 from src/lib.rs on v1.2.3 now",
            vec![
                ("merged with ", Primary),
                ("4fa14ce3 ", Secondary),
                ("at ", Primary),
                ("21:29 ", Secondary),
                ("from ", Primary),
                ("src/lib.rs ", Secondary),
                ("on ", Primary),
                ("v1.2.3 ", Secondary),
                ("now", Primary),
            ],
        ),
        (
            "harness: 812/2115 tests",
            vec![("harness: 812/2115 tests", Primary)],
        ),
        ("", vec![]),
    ]);
}

#[test]
fn pieces_cover_the_line_after_its_indent() {
    for text in ["   Compiling a v1 (x)", "  plain words here", "\tfailed: x"] {
        let pieces = tiers(text);
        let indent = text.len() - text.trim_start().len();
        assert_eq!(
            pieces.first().map(|(r, _)| r.start),
            Some(indent),
            "{text:?}"
        );
        assert_eq!(
            pieces.last().map(|(r, _)| r.end),
            Some(text.len()),
            "{text:?}"
        );
        for pair in pieces.windows(2) {
            assert_eq!(pair[0].0.end, pair[1].0.start, "{text:?}");
        }
    }
}

#[test]
fn runner_paths_shorten_to_the_path_in_the_repo() {
    let work = "/home/boxd/aura-queue/8ca31cee/work/repo-1e3d4a3f4457700b";
    let cases = [
        (
            format!("   Compiling aura v0.1.0 ({work}/worktree/repos/aura-harness/crates/aura)"),
            "   Compiling aura v0.1.0 (repos/aura-harness/crates/aura)".to_string(),
        ),
        (
            format!("cd {work}/worker-2/repos/x && make"),
            "cd repos/x && make".to_string(),
        ),
        (
            format!("Running unittests ({work}/cargo-target/debug/deps/aura-0a1b)"),
            "Running unittests (cargo-target/debug/deps/aura-0a1b)".to_string(),
        ),
        (format!("in {work}/worktree"), "in .".to_string()),
        (
            format!("{work}/worktree/a.rs and '{work}/worktree/b.rs'"),
            "a.rs and 'b.rs'".to_string(),
        ),
        (
            "--manifest-path=/x/repo-1e3d4a3f4457700b/worktree/Cargo.toml".to_string(),
            "--manifest-path=Cargo.toml".to_string(),
        ),
    ];
    for (raw, want) in cases {
        assert_eq!(short_paths(&raw), want, "{raw}");
    }
}

#[test]
fn other_paths_are_left_as_written() {
    for line in [
        "/src/project/worktree/repos/x",
        "/src/repo-1e3d4a3f4457700b/logs/q1.log",
        "repos/repo-1e3d4a3f4457700b/worktree/x",
        "https://github.com/repo-1e3d4a3f4457700b/worktree/x",
        "C:\\work\\repo-1e3d4a3f4457700b\\worktree\\x",
        "no paths here",
    ] {
        assert!(matches!(short_paths(line), Cow::Borrowed(_)), "{line}");
    }
}

#[test]
fn a_step_header_drops_its_name_said_twice() {
    let cases = [
        (
            "▸ build · build: bash .aura/queue-check.sh build · 21:29:36",
            "▸ build · bash .aura/queue-check.sh build · 21:29:36",
        ),
        (
            "▸ merge · fetching aura/x · 21:20:00",
            "▸ merge · fetching aura/x · 21:20:00",
        ),
        ("▸ landed · 21:40:02", "▸ landed · 21:40:02"),
        ("build: bash x", "build: bash x"),
    ];
    for (raw, want) in cases {
        assert_eq!(shown_text(raw), want, "{raw}");
    }
    assert!(matches!(shown_text("plain"), Cow::Borrowed("plain")));
}

#[test]
fn a_look_styles_each_tier_and_leaves_the_indent_plain() {
    let theme = Theme::default();
    let look = OutputLook::of(&theme);
    let spans = styled("   Compiling aura v0.1.0", look);
    let text: Vec<&str> = spans.iter().map(|span| &*span.content).collect();
    assert_eq!(text, ["   ", "Compiling", " aura", " v0.1.0"]);
    assert_eq!(spans[0].style, Style::default());
    assert_eq!(spans[1].style.fg, Some(theme.colors.secondary));
    assert!(crate::design::is_terminal_text(spans[1].style));
    assert_eq!(spans[2].style.fg, Some(theme.colors.text));
    let failed = styled("error: no", look);
    assert_eq!(failed[0].style.fg, Some(theme.colors.error));
}
