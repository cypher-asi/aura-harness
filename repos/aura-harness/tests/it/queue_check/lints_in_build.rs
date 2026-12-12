//! The lints compiled with the build: when the toolchain's clippy driver
//! denies the script's probe warning, every cargo build and test runs
//! with it as cargo's workspace wrapper (`--config`) and no separate
//! `cargo clippy` pass runs; a lint failing the build ends the output
//! with the fix. Without such a driver, the lints run as their own pass
//! (`clippy.rs`).

use super::*;

const DRIVER: (&str, &str) = ("QUEUE_CHECK_STUB_DRIVER", "1");
const RECORD: (&str, &str) = ("QUEUE_CHECK_RECORD_CLIPPY", "1");

/// The cargo flag that makes the stub driver of `repo` the wrapper.
fn linted(repo: &Repo) -> String {
    format!(
        "--config build.rustc-workspace-wrapper=\"{}/.stub-sysroot/bin/clippy-driver\"",
        repo.path().display()
    )
}

#[test]
fn every_build_and_test_compiles_through_clippy_and_no_lint_pass_runs() {
    let repo = harness();
    repo.merge_entry_changing(&["crates/app/src/lib.rs", "gateway/src/main.rs"]);
    let flag = linted(&repo);
    let (ok, calls, out) = repo.check_output("build", &[DRIVER, RECORD]);
    assert!(ok, "{out}");
    assert_eq!(
        calls,
        [
            format!("build {flag} --all-targets -p app -p aura"),
            format!(
                "build --all-targets {flag} --manifest-path repos/aura-gateway/Cargo.toml --workspace"
            ),
        ]
    );
    assert!(
        out.contains("queue-check: lints: compiled with the build"),
        "{out}"
    );

    let nextest = ("QUEUE_CHECK_STUB_NEXTEST", "1");
    let (ok, calls) = repo.check_with("test", &[DRIVER, RECORD, nextest]);
    assert!(ok);
    assert_eq!(
        calls,
        [
            format!("nextest run {flag} --no-tests=pass -p app -p aura"),
            format!("test {flag} --manifest-path repos/aura-gateway/Cargo.toml --workspace"),
        ],
        "the build's artifacts, no clippy pass"
    );
}

#[test]
fn a_lint_failing_the_build_ends_with_the_fix() {
    let repo = harness();
    repo.merge_entry_changing(&["crates/app/src/lib.rs"]);
    let fail = repo.path().join(".fail-once");
    fs::write(
        &fail,
        "error: this `if` has identical blocks\n  = note: `-D clippy::if-same-then-else` implied by `-D warnings`\n",
    )
    .unwrap();
    let env = [DRIVER, ("QUEUE_CHECK_FAIL_ONCE", fail.to_str().unwrap())];
    let (code, calls, out) = repo.check_status("build", &env);
    assert_eq!(code, Some(101), "{out}");
    assert_eq!(calls.len(), 1, "{calls:?}");
    let last = out.lines().last().unwrap_or_default();
    assert!(
        last.starts_with("queue-check: lints: a warning failed the build"),
        "{last}"
    );
    assert!(
        last.contains("cargo clippy --workspace --all-targets"),
        "{last}"
    );

    // Any other compile error says nothing of lints.
    fs::write(&fail, "error[E0308]: mismatched types\n").unwrap();
    let (code, _, out) = repo.check_status("build", &env);
    assert_eq!(code, Some(101), "{out}");
    assert!(!out.contains("queue-check: lints: a warning"), "{out}");
}

#[test]
fn a_driver_that_lets_the_probe_through_lints_in_a_pass_of_its_own() {
    let repo = harness();
    repo.merge_entry_changing(&["crates/app/src/lib.rs"]);
    let lax = ("QUEUE_CHECK_STUB_DRIVER", "lax");
    let (ok, calls) = repo.check_with("build", &[lax, RECORD]);
    assert!(ok);
    assert_eq!(
        calls,
        [
            "clippy --all-targets -p app -p aura -- -D warnings",
            "build --all-targets -p app -p aura",
        ]
    );
}

#[test]
fn switched_off_nothing_is_linted_and_a_diagnosis_rerun_keeps_the_driver() {
    let repo = harness();
    repo.merge_entry_changing(&["crates/app/src/lib.rs"]);
    let off = ("AURA_QUEUE_CLIPPY", "0");
    let (ok, calls) = repo.check_with("build", &[DRIVER, RECORD, off]);
    assert!(ok);
    assert_eq!(calls, ["build --all-targets -p app -p aura"]);

    // The rerun builds as the build check did, so it finds its artifacts.
    let rerun = ("AURA_QUEUE_TESTS", "t");
    let (ok, calls) = repo.check_with("test", &[DRIVER, RECORD, rerun]);
    assert!(ok);
    assert_eq!(
        calls,
        [format!(
            "test {} -p app -p aura -- --exact t",
            linted(&repo)
        )]
    );
}
