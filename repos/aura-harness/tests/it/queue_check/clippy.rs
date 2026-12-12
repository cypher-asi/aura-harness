//! The lints as a pass of their own, as they run when the toolchain's
//! clippy driver can't compile them with the build (the stub `rustc`'s
//! default; `lints_in_build.rs` has the driver): `cargo clippy
//! --all-targets ... -- -D warnings` for each project an entry gets
//! checked, after the format and size checks and before anything is
//! built. The harness lints the crates it picks; the other projects lint
//! their whole workspace with their build's flags. A warning fails the
//! entry with the fix as its last line; without clippy the check exits
//! 127, the runner's trouble.

use super::wasm::WASM_LINT;
use super::*;

const RECORD: (&str, &str) = ("QUEUE_CHECK_RECORD_CLIPPY", "1");
const WARNS: (&str, &str) = ("QUEUE_CHECK_CLIPPY_WARNS", "1");

/// The lint step of a project other than the harness: its manifest and
/// its whole workspace.
fn project_lint(dir: &str) -> String {
    format!(
        "clippy --all-targets --manifest-path repos/{dir}/Cargo.toml --workspace -- -D warnings"
    )
}

/// The harness beside the gateway, aura-db, zui, z-billing and aura-api.
fn every_project() -> Repo {
    let repo = harness();
    for project in ["aura-db", "zui", "z-billing", "aura-api"] {
        repo.write(&format!("{project}/Cargo.toml"), "[workspace]\n");
    }
    repo.commit("projects");
    repo
}

#[test]
fn a_harness_change_lints_the_picked_crates_before_building_them() {
    let cases = [
        ("build", "build --all-targets -p app -p aura"),
        ("test", "test -p app -p aura"),
    ];
    for (check, then) in cases {
        let repo = harness();
        repo.merge_entry_changing(&["crates/app/src/lib.rs"]);
        let (ok, calls) = repo.check_with(check, &[RECORD]);
        assert!(ok, "{check}");
        assert_eq!(
            calls,
            ["clippy --all-targets -p app -p aura -- -D warnings", then],
            "{check}"
        );
    }
}

#[test]
fn each_project_lints_its_own_workspace_with_its_build_flags() {
    // aura-api builds with aura-db by path: aura-db's code lints both.
    let cases = [
        ("gateway/src/main.rs", vec![project_lint("aura-gateway")]),
        (
            "aura-db/src/lib.rs",
            vec![project_lint("aura-db"), project_lint("aura-api")],
        ),
        ("zui/src/lib.rs", vec![project_lint("zui")]),
        (
            "z-billing/crates/z-billing-core/src/lib.rs",
            vec![project_lint("z-billing")],
        ),
        (
            "aura-api/crates/aura-api/src/main.rs",
            vec![project_lint("aura-api")],
        ),
    ];
    for (file, lints) in cases {
        let repo = every_project();
        repo.merge_entry_changing(&[file]);
        let (ok, calls) = repo.check_with("build", &[RECORD]);
        assert!(ok, "{file}");
        let n = lints.len();
        assert_eq!(calls.len(), 2 * n, "{file}: {calls:?}");
        assert_eq!(calls[..n], lints, "{file}");
        assert!(
            calls[n..].iter().all(|call| call.starts_with("build ")),
            "{file}: {calls:?}"
        );
    }
}

#[test]
fn the_toolchain_pin_lints_every_project_first() {
    let repo = every_project();
    repo.merge_entry_changing(&["top:rust-toolchain.toml"]);
    let (ok, calls) = repo.check_with("build", &[RECORD]);
    assert!(ok);
    let lints = [
        "clippy --all-targets --workspace -- -D warnings".to_string(),
        project_lint("aura-gateway"),
        project_lint("aura-db"),
        project_lint("zui"),
        project_lint("z-billing"),
        project_lint("aura-api"),
    ];
    assert_eq!(calls[..6], lints, "{calls:?}");
    // The harness's whole workspace includes the web client's crates:
    // their wasm32 lint follows the harness's build, before the others'.
    assert!(calls[6].starts_with("build "), "{calls:?}");
    assert_eq!(calls[7], WASM_LINT, "{calls:?}");
    assert!(
        calls[8..].iter().all(|call| call.starts_with("build ")),
        "{calls:?}"
    );
}

#[test]
fn a_warning_fails_the_entry_with_the_fix_and_nothing_is_built() {
    let cases = [
        (
            "crates/app/src/lib.rs",
            "harness",
            "` in repos/aura-harness",
        ),
        (
            "z-billing/crates/z-billing-core/src/lib.rs",
            "z-billing",
            "--all-targets -- -D warnings` in repos/z-billing",
        ),
    ];
    for (file, project, fix) in cases {
        for check in ["build", "test"] {
            let repo = every_project();
            repo.merge_entry_changing(&[file]);
            let (code, calls, out) = repo.check_status(check, &[WARNS]);
            assert_eq!(code, Some(101), "{file} {check}: {out}");
            assert_eq!(calls.len(), 1, "{file} {check}: built anyway: {calls:?}");
            assert!(calls[0].starts_with("clippy "), "{calls:?}");
            let last = out.lines().last().unwrap_or_default();
            assert!(
                last.starts_with(&format!("queue-check: {project}: clippy failed")),
                "{last}"
            );
            assert!(last.contains(fix), "{last}");
        }
    }
}

#[test]
fn switched_off_diagnosis_reruns_and_docs_lint_nothing() {
    // `AURA_QUEUE_CLIPPY=1` is the default: the docs case sets nothing.
    let cases: [(&[&str], (&str, &str)); 3] = [
        (&["crates/app/src/lib.rs"], ("AURA_QUEUE_CLIPPY", "0")),
        (&["crates/app/src/lib.rs"], ("AURA_QUEUE_TESTS", "t")),
        (&["docs/x.md"], ("AURA_QUEUE_CLIPPY", "1")),
    ];
    for (files, switch) in cases {
        let repo = harness();
        repo.merge_entry_changing(files);
        let env = [switch, WARNS];
        let (ok, calls) = repo.check_with("test", &env);
        assert!(ok, "{files:?} {env:?}");
        assert!(
            calls.iter().all(|call| !call.starts_with("clippy")),
            "{files:?} {env:?}: {calls:?}"
        );
    }
}

#[test]
fn without_clippy_the_check_exits_127_as_the_runners_trouble() {
    let repo = harness();
    repo.merge_entry_changing(&["crates/app/src/lib.rs"]);
    let (code, calls, out) = repo.check_status("build", &[("QUEUE_CHECK_NO_CLIPPY", "1")]);
    assert_eq!(code, Some(127), "{out}");
    assert!(calls.is_empty(), "{calls:?}");
    assert!(out.contains("rustup component add clippy"), "{out}");
}
