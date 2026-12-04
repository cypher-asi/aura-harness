//! The changelog fragment check: an entry that changes a harness
//! fragment or `CHANGELOG.md` runs the root package's
//! `changelog_fragments` tests, even when it changes no crate, unless the
//! crates it picks already test the root package.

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
