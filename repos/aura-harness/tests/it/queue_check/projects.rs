//! The checks of aura-db and of files at the repo's top.

use super::*;

/// What aura-db's test check runs.
const DB_TEST: &str = "test --manifest-path repos/aura-db/Cargo.toml --workspace";

#[test]
fn an_aura_db_change_runs_its_own_check_and_waits_for_it() {
    let repo = Repo::new(true);
    repo.merge_entry_changing(&["aura-db/README.md"]);
    let (ok, calls) = repo.check("test");
    assert!(ok);
    assert!(
        calls.is_empty(),
        "no aura-db yet, and no harness: {calls:?}"
    );

    let repo = Repo::new(true);
    repo.write("aura-db/Cargo.toml", "[workspace]\n");
    repo.commit("aura-db");
    repo.merge_entry_changing(&["aura-db/crates/aura-db/src/lib.rs"]);
    let (ok, calls) = repo.check("test");
    assert!(ok);
    assert_eq!(calls, [DB_TEST], "the harness doesn't use it yet");
}

#[test]
fn an_aura_db_change_checks_the_harness_once_the_harness_uses_it() {
    let repo = Repo::new(true);
    repo.write("aura-db/Cargo.toml", "[workspace]\n");
    repo.write("Cargo.lock", "[[package]]\nname = \"aura-db\"\n");
    repo.commit("the harness depends on aura-db");
    repo.merge_entry_changing(&["aura-db/crates/aura-db/src/lib.rs"]);
    let (ok, calls) = repo.check("test");
    assert!(ok);
    assert_eq!(calls, [HARNESS_TEST, DB_TEST]);
}

#[test]
fn a_change_at_the_top_runs_what_it_can_break() {
    // The toolchain pin: every project's check.
    let repo = Repo::new(true);
    repo.merge_entry_changing(&["top:rust-toolchain.toml"]);
    let (_, calls) = repo.check("test");
    assert_eq!(calls, [HARNESS_TEST, GATEWAY_TEST]);
    // Company docs, the workflows and the editor rules: nothing.
    let repo = Repo::new(true);
    repo.merge_entry_changing(&[
        "top:docs/monorepo.md",
        "top:.github/CODEOWNERS",
        "top:README.md",
    ]);
    let (ok, calls) = repo.check("test");
    assert!(ok);
    assert!(calls.is_empty(), "{calls:?}");
    // Any other file at the top: the whole harness, to be safe.
    let repo = Repo::new(true);
    repo.merge_entry_changing(&["top:Makefile"]);
    let (_, calls) = repo.check("test");
    assert_eq!(calls, [HARNESS_TEST]);
}
