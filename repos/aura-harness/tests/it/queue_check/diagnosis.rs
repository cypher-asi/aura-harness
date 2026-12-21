//! The queue's diagnosis reruns (`AURA_QUEUE_TESTS`): every project's
//! test check runs only the named tests, exactly, not its whole suite.
//! Before, only the harness's were narrowed, so a rerun of the changelog
//! test on the target also ran aura-api's whole suite, and a flaky test
//! there failed the rerun of a test that passed.

use super::projects::DB_TEST;
use super::*;

const ZUI_TEST: &str = "test --manifest-path repos/zui/Cargo.toml --workspace";
const API_TEST: &str = "test --manifest-path repos/aura-api/Cargo.toml --workspace";
const FRAGMENT_TEST: &str = "test -p aura --test it changelog_fragments::";
/// The names a diagnosis passes, and the libtest arguments they become.
const NAMED: (&str, &str) = ("AURA_QUEUE_TESTS", "a::one b::two");
const EXACT: &str = " -- --exact a::one b::two";

/// The harness beside the gateway, aura-db, zui and aura-api.
fn every_project() -> Repo {
    let repo = Repo::new(true);
    for project in ["aura-db", "zui", "aura-api"] {
        repo.write(&format!("{project}/Cargo.toml"), "[workspace]\n");
    }
    repo.commit("projects");
    repo
}

/// `calls` with the diagnosis's arguments after each.
fn narrowed(calls: &[&str]) -> Vec<String> {
    calls.iter().map(|call| format!("{call}{EXACT}")).collect()
}

#[test]
fn a_diagnosis_runs_only_the_named_tests_in_every_project() {
    let every = [HARNESS_TEST, GATEWAY_TEST, DB_TEST, ZUI_TEST, API_TEST];
    let repo = every_project();
    repo.merge_entry_changing(&["top:rust-toolchain.toml"]);
    let (ok, calls, out) = repo.check_output("test", &[NAMED]);
    assert!(ok, "{out}");
    assert_eq!(calls, narrowed(&every), "{out}");
    assert!(
        out.contains(&format!("aura-api: cargo {API_TEST}{EXACT}")),
        "the command line says so: {out}"
    );

    // An entry's own check runs every test, as before.
    let (ok, calls) = repo.check("test");
    assert!(ok);
    assert_eq!(calls, every);
}

#[test]
fn a_diagnosis_of_a_fragment_runs_only_the_named_tests() {
    let repo = Repo::new(false);
    repo.merge_entry_changing(&["changelog.d/x.md"]);
    let (ok, calls) = repo.check_with("test", &[NAMED]);
    assert!(ok);
    assert_eq!(calls, narrowed(&[FRAGMENT_TEST]));
    assert_eq!(repo.check("test").1, [FRAGMENT_TEST]);
}

#[test]
fn a_build_takes_no_test_names() {
    let repo = every_project();
    repo.merge_entry_changing(&["zui/src/lib.rs"]);
    let (ok, calls) = repo.check_with("build", &[NAMED]);
    assert!(ok);
    assert_eq!(
        calls,
        ["build --all-targets --manifest-path repos/zui/Cargo.toml --workspace"]
    );
}
