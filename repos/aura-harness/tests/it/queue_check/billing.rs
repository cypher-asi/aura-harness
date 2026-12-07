//! The checks of z-billing, the billing service in `repos/z-billing`:
//! its formatting and its own build or test, plain (it has no features),
//! and the fragment check for its changelog alone. No other project
//! builds with it. Its test check's Postgres is in `queue_check_postgres`.

use super::*;

/// What z-billing's test check runs.
const BILLING_TEST: &str = "test --manifest-path repos/z-billing/Cargo.toml --workspace";
const FRAGMENT_TEST: &str = "test -p aura --test it changelog_fragments::";

/// A repo with z-billing beside the harness.
fn harness_beside_billing() -> Repo {
    let repo = Repo::new(true);
    repo.write("z-billing/Cargo.toml", "[workspace]\n");
    repo.commit("z-billing");
    repo
}

#[test]
fn a_billing_change_runs_only_its_own_check_and_waits_for_it() {
    let repo = Repo::new(true);
    repo.merge_entry_changing(&["z-billing/README.md"]);
    let (ok, calls, out) = repo.check_output("test", &[]);
    assert!(ok);
    assert!(calls.is_empty(), "no z-billing yet: {calls:?}");
    assert!(
        out.contains("z-billing: no repos/z-billing/Cargo.toml yet"),
        "{out}"
    );

    let repo = harness_beside_billing();
    repo.merge_entry_changing(&["z-billing/crates/z-billing-core/src/lib.rs"]);
    let (ok, calls) = repo.check("test");
    assert!(ok);
    assert_eq!(calls, [BILLING_TEST], "nothing else builds with it");
    assert_eq!(
        repo.check("build").1,
        ["build --lib --bins --tests --examples --manifest-path repos/z-billing/Cargo.toml --workspace"]
    );
}

#[test]
fn a_billing_change_checks_its_formatting_first() {
    let repo = harness_beside_billing();
    repo.merge_entry_changing(&["z-billing/crates/z-billing-core/src/lib.rs"]);
    let (_, _, out) = repo.check_output("test", &[]);
    assert!(
        out.contains(
            "z-billing: cargo fmt --all --manifest-path repos/z-billing/Cargo.toml -- --check"
        ),
        "{out}"
    );
    let (_, _, out) = repo.check_output("test", &[("AURA_QUEUE_FMT", "0")]);
    assert!(!out.contains("z-billing: cargo fmt"), "{out}");
    let (code, calls, _) = repo.check_status("test", &[("QUEUE_CHECK_NO_RUSTFMT", "1")]);
    assert_ne!(code, Some(0), "a failed format check fails the entry");
    assert!(calls.is_empty(), "nothing is built after it: {calls:?}");
}

#[test]
fn a_billing_fragment_runs_only_the_fragment_check() {
    for files in [
        &["z-billing/changelog.d/x.md"][..],
        &["z-billing/CHANGELOG.md"][..],
    ] {
        let repo = harness_beside_billing();
        repo.merge_entry_changing(files);
        let (ok, calls) = repo.check("test");
        assert!(ok, "{files:?}");
        assert_eq!(calls, [FRAGMENT_TEST], "{files:?}");
    }
}

#[test]
fn the_toolchain_pin_runs_billings_check_too() {
    let repo = harness_beside_billing();
    repo.merge_entry_changing(&["top:rust-toolchain.toml"]);
    let (_, calls) = repo.check("test");
    assert_eq!(calls, [HARNESS_TEST, GATEWAY_TEST, BILLING_TEST]);
}
