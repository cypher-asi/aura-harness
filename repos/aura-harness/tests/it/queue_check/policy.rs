//! The dependency policy: when an entry brings a harness manifest,
//! `Cargo.lock`, `deny.toml` or `workspace-hack/` file, the build check
//! runs `cargo machete`, `cargo deny check bans licenses sources` and the
//! `cargo hakari` checks in the harness before anything is built, as CI's
//! jobs do. A failure ends with the fix. A tool the runner lacks is
//! installed first, prebuilt; one that can't be skips the policy with a
//! warning rather than holding the queue.

use super::*;

const RECORD: (&str, &str) = ("QUEUE_CHECK_RECORD_POLICY", "1");

/// The policy's cargo calls, in order.
const POLICY: [&str; 5] = [
    "machete --skip workspace-hack",
    "deny check bans licenses sources",
    "hakari generate --diff",
    "hakari manage-deps --dry-run",
    "hakari verify",
];

fn policy_calls(calls: &[String]) -> Vec<&str> {
    calls
        .iter()
        .map(String::as_str)
        .filter(|call| POLICY.contains(call))
        .collect()
}

#[test]
fn a_manifest_change_checks_the_dependency_policy_before_the_build() {
    let files = [
        "crates/app/Cargo.toml",
        "Cargo.lock",
        "deny.toml",
        "workspace-hack/Cargo.toml",
    ];
    for file in files {
        let repo = harness();
        repo.merge_entry_changing(&[file]);
        let (ok, calls) = repo.check_with("build", &[RECORD]);
        assert!(ok, "{file}");
        assert_eq!(calls[..5], POLICY, "{file}: {calls:?}");
        assert!(
            calls[5..].iter().all(|call| call.starts_with("build ")),
            "{file}: {calls:?}"
        );
    }
}

#[test]
fn the_test_check_code_and_switched_off_leave_the_policy_alone() {
    let cases: [(&str, &str, (&str, &str)); 4] = [
        ("crates/app/Cargo.toml", "test", ("AURA_QUEUE_POLICY", "1")),
        ("crates/app/src/lib.rs", "build", ("AURA_QUEUE_POLICY", "1")),
        ("crates/app/Cargo.toml", "build", ("AURA_QUEUE_POLICY", "0")),
        ("docs/x.md", "build", ("AURA_QUEUE_POLICY", "1")),
    ];
    for (file, check, switch) in cases {
        let repo = harness();
        repo.merge_entry_changing(&[file]);
        let (ok, calls) = repo.check_with(check, &[RECORD, switch]);
        assert!(ok, "{file} {check}");
        assert!(policy_calls(&calls).is_empty(), "{file} {check}: {calls:?}");
    }
}

#[test]
fn a_change_it_cannot_read_checks_the_policy() {
    let repo = harness();
    let (ok, calls) = repo.check_with("build", &[RECORD, ("AURA_QUEUE_BASE", "no-such-commit")]);
    assert!(ok);
    assert_eq!(policy_calls(&calls), POLICY, "{calls:?}");
}

#[test]
fn a_policy_failure_fails_the_entry_with_the_fix_and_nothing_is_built() {
    let cases = [
        ("machete", "remove the dependencies it names"),
        ("deny", "or deny.toml if the policy should allow it"),
        (
            "hakari",
            "`cargo hakari generate && cargo hakari manage-deps` in repos/aura-harness",
        ),
    ];
    for (tool, fix) in cases {
        let repo = harness();
        repo.merge_entry_changing(&["crates/app/Cargo.toml"]);
        let (code, calls, out) =
            repo.check_status("build", &[RECORD, ("QUEUE_CHECK_POLICY_FAILS", tool)]);
        assert_eq!(code, Some(1), "{tool}: {out}");
        assert!(
            calls.last().is_some_and(|call| call.starts_with(tool)),
            "{tool}: {calls:?}"
        );
        assert!(
            calls.iter().all(|call| !call.starts_with("build ")),
            "{tool}: built anyway: {calls:?}"
        );
        let last = out.lines().last().unwrap_or_default();
        assert!(
            last.starts_with(&format!("queue-check: policy: `cargo {tool}")),
            "{last}"
        );
        assert!(last.contains(fix), "{tool}: {last}");
    }
}

#[test]
fn a_missing_policy_tool_is_installed_prebuilt_and_the_policy_runs() {
    let repo = harness();
    repo.merge_entry_changing(&["Cargo.lock"]);
    let installed = repo.path().join(".installed");
    let installed = installed.to_str().unwrap();
    let env = [
        RECORD,
        ("QUEUE_CHECK_NO_POLICY_TOOL", "hakari"),
        ("QUEUE_CHECK_STUB_BINSTALL", "1"),
        ("QUEUE_CHECK_BINSTALL_WORKS", installed),
        ("AURA_QUEUE_INSTALL", "1"),
    ];
    let (code, calls, out) = repo.check_status("build", &env);
    assert_eq!(code, Some(0), "{out}");
    let install = calls.first().map_or("", String::as_str);
    assert!(install.starts_with("binstall "), "{calls:?}");
    assert!(
        install.contains("--disable-strategies compile"),
        "{install}"
    );
    assert!(install.ends_with(" cargo-hakari"), "{install}");
    assert_eq!(policy_calls(&calls), POLICY, "{calls:?}");
}

#[test]
fn a_policy_tool_that_cannot_be_installed_skips_the_policy_with_a_warning() {
    let repo = harness();
    repo.merge_entry_changing(&["Cargo.lock"]);
    let env = [
        RECORD,
        ("QUEUE_CHECK_NO_POLICY_TOOL", "hakari"),
        ("QUEUE_CHECK_STUB_BINSTALL", "1"),
        ("AURA_QUEUE_INSTALL", "1"),
    ];
    let (code, calls, out) = repo.check_status("build", &env);
    assert_eq!(code, Some(0), "{out}");
    assert!(policy_calls(&calls).is_empty(), "{calls:?}");
    assert!(
        calls.iter().any(|call| call.starts_with("build ")),
        "{calls:?}"
    );
    assert!(
        out.contains("policy: warning: cargo-hakari not installed"),
        "{out}"
    );
    assert!(
        out.contains("`cargo binstall --locked cargo-hakari`"),
        "{out}"
    );
}

#[test]
fn with_installs_off_a_missing_policy_tool_installs_nothing() {
    let repo = harness();
    repo.merge_entry_changing(&["Cargo.lock"]);
    let env = [RECORD, ("QUEUE_CHECK_NO_POLICY_TOOL", "deny")];
    let (code, calls, out) = repo.check_status("build", &env);
    assert_eq!(code, Some(0), "{out}");
    assert!(
        calls.iter().all(|call| !call.starts_with("binstall")),
        "{calls:?}"
    );
    assert!(policy_calls(&calls).is_empty(), "{calls:?}");
    assert!(
        out.contains("policy: warning: cargo-deny not installed"),
        "{out}"
    );
}
