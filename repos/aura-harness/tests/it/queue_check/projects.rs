//! The checks of aura-db and of files at the repo's top.

use super::*;

/// What aura-db's test check runs.
pub(super) const DB_TEST: &str = "test --manifest-path repos/aura-db/Cargo.toml --workspace";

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

/// Without a workspace to read, as here, every harness crate is checked.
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

/// A harness that uses aura-db: `store` depends on it and the root
/// package `aura` on `store`; `ui` doesn't reach it.
pub(super) fn harness_using_db() -> Repo {
    let repo = Repo::new(true);
    repo.write("aura-db/Cargo.toml", "[workspace]\n");
    repo.write("Cargo.lock", "[[package]]\nname = \"aura-db\"\n");
    for dir in ["crates/store", "crates/ui"] {
        repo.write(&format!("{dir}/src/lib.rs"), "//\n");
        repo.write(&format!("{dir}/Cargo.toml"), "[lib]\ndoctest = false\n");
    }
    repo.write(
        "Cargo.toml",
        "[package]\nname = \"aura\"\n\n[lib]\ndoctest = false\n",
    );
    repo.commit("the harness depends on aura-db");
    repo.workspace(
        &[("aura", ""), ("store", "crates/store"), ("ui", "crates/ui")],
        // `cargo tree -i`: who depends on each, directly or not.
        &[("aura-db", "store aura"), ("store", "aura"), ("ui", "aura")],
    );
    repo
}

#[test]
fn an_aura_db_change_checks_only_the_harness_crates_that_use_it() {
    let repo = harness_using_db();
    repo.merge_entry_changing(&["aura-db/crates/aura-db/src/lib.rs"]);
    let (ok, calls) = repo.check("test");
    assert!(ok);
    assert_eq!(
        calls,
        ["test -p aura -p store", DB_TEST],
        "`ui` doesn't build with aura-db"
    );
    assert_eq!(
        repo.check("build").1[0],
        "build --lib --bins --tests --examples -p aura -p store"
    );

    // With a harness crate changed too, both sets.
    let repo = harness_using_db();
    repo.merge_entry_changing(&["aura-db/crates/aura-db/src/lib.rs", "crates/ui/src/lib.rs"]);
    let (_, calls) = repo.check("test");
    assert_eq!(calls, ["test -p aura -p store -p ui", DB_TEST]);

    // Selection off: the whole harness.
    let repo = harness_using_db();
    repo.merge_entry_changing(&["aura-db/crates/aura-db/src/lib.rs"]);
    let (_, calls) = repo.check_with("test", &[("AURA_QUEUE_SELECT", "0")]);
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
