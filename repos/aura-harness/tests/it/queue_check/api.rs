//! The checks of aura-api, the backend Aura API in `repos/aura-api`: its
//! formatting and its own build or test, under `SQLX_OFFLINE=true` as
//! aura-db's, and the fragment check for its changelog alone. It depends
//! on aura-db by path, so aura-db's code runs its check too; no other
//! project builds with it, and it needs no Postgres.

use super::projects::DB_TEST;
use super::*;

/// What aura-api's test check runs.
const API_TEST: &str = "test --manifest-path repos/aura-api/Cargo.toml --workspace";
const API_BUILD: &str =
    "build --lib --bins --tests --examples --manifest-path repos/aura-api/Cargo.toml --workspace";
const FRAGMENT_TEST: &str = "test -p aura --test it changelog_fragments::";

/// A repo with aura-api beside the harness.
fn harness_beside_api() -> Repo {
    let repo = Repo::new(true);
    repo.write("aura-api/Cargo.toml", "[workspace]\n");
    repo.commit("aura-api");
    repo
}

/// A repo with aura-api and the aura-db it builds with beside the harness,
/// which doesn't use aura-db.
fn api_beside_db() -> Repo {
    let repo = harness_beside_api();
    repo.write("aura-db/Cargo.toml", "[workspace]\n");
    repo.commit("aura-db");
    repo
}

#[test]
fn an_api_change_runs_only_its_own_check_and_waits_for_it() {
    let repo = Repo::new(true);
    repo.merge_entry_changing(&["aura-api/README.md"]);
    let (ok, calls, out) = repo.check_output("test", &[]);
    assert!(ok);
    assert!(calls.is_empty(), "no aura-api yet: {calls:?}");
    assert!(
        out.contains("aura-api: no repos/aura-api/Cargo.toml yet; skipped"),
        "{out}"
    );

    let repo = harness_beside_api();
    repo.merge_entry_changing(&["aura-api/crates/aura-api/src/main.rs"]);
    let (ok, calls, out) = repo.check_output("test", &[]);
    assert!(ok);
    assert_eq!(calls, [API_TEST], "nothing else builds with it");
    assert!(
        out.contains(&format!("aura-api: cargo {API_TEST}")),
        "{out}"
    );
    assert_eq!(repo.check("build").1, [API_BUILD]);
}

#[test]
fn an_api_change_checks_its_formatting_first() {
    let repo = harness_beside_api();
    repo.merge_entry_changing(&["aura-api/crates/aura-api/src/main.rs"]);
    let (_, _, out) = repo.check_output("test", &[]);
    assert!(
        out.contains(
            "aura-api: cargo fmt --all --manifest-path repos/aura-api/Cargo.toml -- --check"
        ),
        "{out}"
    );
    let (_, _, out) = repo.check_output("test", &[("AURA_QUEUE_FMT", "0")]);
    assert!(!out.contains("aura-api: cargo fmt"), "{out}");
    let (_, _, out) = repo.check_output("test", &[("AURA_QUEUE_TESTS", "t")]);
    assert!(!out.contains("aura-api: cargo fmt"), "{out}");
    let (code, calls, _) = repo.check_status("test", &[("QUEUE_CHECK_NO_RUSTFMT", "1")]);
    assert_ne!(code, Some(0), "a failed format check fails the entry");
    assert!(calls.is_empty(), "nothing is built after it: {calls:?}");
}

#[test]
fn an_api_fragment_runs_only_the_fragment_check() {
    for files in [
        &["aura-api/changelog.d/x.md"][..],
        &["aura-api/CHANGELOG.md"][..],
    ] {
        let repo = harness_beside_api();
        repo.merge_entry_changing(files);
        let (ok, calls) = repo.check("test");
        assert!(ok, "{files:?}");
        assert_eq!(calls, [FRAGMENT_TEST], "{files:?}");
    }
}

#[test]
fn an_aura_db_change_checks_aura_api_too() {
    let repo = api_beside_db();
    repo.merge_entry_changing(&["aura-db/crates/aura-db/src/lib.rs"]);
    let (ok, calls) = repo.check("test");
    assert!(ok);
    assert_eq!(calls, [DB_TEST, API_TEST], "aura-api builds with aura-db");
    assert_eq!(repo.check("build").1[1], API_BUILD);

    // aura-db's changelog is no aura-db code.
    let repo = api_beside_db();
    repo.merge_entry_changing(&["aura-db/changelog.d/x.md"]);
    assert_eq!(repo.check("test").1, [FRAGMENT_TEST]);
}

#[test]
fn the_toolchain_pin_runs_apis_check_too() {
    let repo = harness_beside_api();
    repo.merge_entry_changing(&["top:rust-toolchain.toml"]);
    let (_, calls) = repo.check("test");
    assert_eq!(calls, [HARNESS_TEST, GATEWAY_TEST, API_TEST]);
}
