//! The changelog fragment check: an entry that changes a fragment or
//! `CHANGELOG.md` of the harness or of aura-db runs the root package's
//! `changelog_fragments` tests, even when it changes no crate, unless the
//! crates it picks already test the root package.

use super::projects::{harness_using_db, DB_TEST};
use super::*;

const FRAGMENT_TEST: &str = "test -p aura --test it changelog_fragments::";
const FRAGMENT_BUILD: &str = "build -p aura --test it";

#[test]
fn a_changelog_fragment_runs_the_fragment_check() {
    let cases: [(&[&str], &[&str]); 5] = [
        (&["changelog.d/x.md"], &[FRAGMENT_TEST]),
        (&["CHANGELOG.md"], &[FRAGMENT_TEST]),
        // As q996 was: docs and a fragment, and no crate.
        (&["docs/x.md", "changelog.d/x.md"], &[FRAGMENT_TEST]),
        // The picked crates already test the root package.
        (
            &["changelog.d/x.md", "crates/app/src/lib.rs"],
            &["test -p app -p aura"],
        ),
        (&["changelog.d/x.md", "Cargo.lock"], &[HARNESS_TEST]),
    ];
    for (files, expected) in cases {
        let repo = harness();
        repo.merge_entry_changing(files);
        let (ok, calls) = repo.check("test");
        assert!(ok, "{files:?}");
        assert_eq!(calls, expected, "{files:?}");
    }
}

#[test]
fn the_fragment_check_builds_and_tests_the_same_with_or_without_nextest() {
    let repo = harness();
    repo.merge_entry_changing(&["changelog.d/x.md"]);
    assert_eq!(repo.check("build").1, [FRAGMENT_BUILD]);
    let nextest = [("QUEUE_CHECK_STUB_NEXTEST", "1")];
    assert_eq!(repo.check_with("test", &nextest).1, [FRAGMENT_TEST]);
}

#[test]
fn a_gateway_fragment_runs_only_the_gateways_check() {
    let repo = harness();
    repo.merge_entry_changing(&["gateway/changelog.d/x.md"]);
    assert_eq!(repo.check("test").1, [GATEWAY_TEST]);
}

/// A repo with aura-db that the harness doesn't use yet.
fn harness_beside_db() -> Repo {
    let repo = Repo::new(true);
    repo.write("aura-db/Cargo.toml", "[workspace]\n");
    repo.commit("aura-db");
    repo
}

#[test]
fn an_aura_db_fragment_runs_only_the_fragment_check() {
    let cases: [&[&str]; 3] = [
        &["aura-db/changelog.d/x.md"],
        &["aura-db/CHANGELOG.md"],
        &["top:docs/x.md", "aura-db/changelog.d/x.md"],
    ];
    for files in cases {
        for (name, repo) in [
            ("beside", harness_beside_db()),
            ("using", harness_using_db()),
        ] {
            repo.merge_entry_changing(files);
            let (ok, calls) = repo.check("test");
            assert!(ok, "{name}: {files:?}");
            assert_eq!(
                calls,
                [FRAGMENT_TEST],
                "{name}: {files:?}: neither aura-db's check nor its users"
            );
        }
    }
}

#[test]
fn an_aura_db_fragment_builds_the_fragment_check() {
    let repo = harness_using_db();
    repo.merge_entry_changing(&["aura-db/changelog.d/x.md"]);
    assert_eq!(repo.check("build").1, [FRAGMENT_BUILD]);
}

#[test]
fn an_aura_db_fragment_with_aura_db_code_runs_both() {
    let files = &[
        "aura-db/changelog.d/x.md",
        "aura-db/crates/aura-db/src/lib.rs",
    ];
    let repo = harness_beside_db();
    repo.merge_entry_changing(files);
    let (ok, calls) = repo.check("test");
    assert!(ok);
    assert_eq!(calls, [FRAGMENT_TEST, DB_TEST]);

    // aura-db's users include the root package, which runs the check.
    let repo = harness_using_db();
    repo.merge_entry_changing(files);
    let (ok, calls) = repo.check("test");
    assert!(ok);
    assert_eq!(calls, ["test -p aura -p store", DB_TEST]);
}
