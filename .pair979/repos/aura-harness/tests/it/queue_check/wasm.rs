//! The web client's crates, `aura-ui` and `aura-ui-wire`, must build for
//! `wasm32-unknown-unknown` (P12): the build check lints them for that
//! target after the harness's build whenever the harness crates it picks
//! include either. A missing target is added with rustup first; when
//! rustup can't, the check exits 127, the runner's trouble.

use super::*;

const RECORD: (&str, &str) = ("QUEUE_CHECK_RECORD_CLIPPY", "1");

/// The lint of the web client's crates for wasm32.
pub(super) const WASM_LINT: &str =
    "clippy --target wasm32-unknown-unknown -p aura-ui -p aura-ui-wire -- -D warnings";

/// A harness of the wire types, the UI on them, an app on both and the
/// root package on the app.
fn web_harness() -> Repo {
    let repo = Repo::new(true);
    for dir in ["crates/ui/aura-ui-wire", "crates/ui/aura-ui", "crates/app"] {
        repo.write(&format!("{dir}/src/lib.rs"), "//\n");
        repo.write(&format!("{dir}/Cargo.toml"), "[lib]\ndoctest = false\n");
    }
    repo.write(
        "Cargo.toml",
        "[package]\nname = \"aura\"\n\n[lib]\ndoctest = false\n",
    );
    repo.commit("crates");
    repo.workspace(
        &[
            ("aura", ""),
            ("aura-ui-wire", "crates/ui/aura-ui-wire"),
            ("aura-ui", "crates/ui/aura-ui"),
            ("app", "crates/app"),
        ],
        &[
            ("aura-ui-wire", "aura-ui app aura"),
            ("aura-ui", "app aura"),
            ("app", "aura"),
        ],
    );
    repo
}

#[test]
fn a_web_client_crate_change_lints_both_for_wasm32_after_the_build() {
    for file in [
        "crates/ui/aura-ui-wire/src/lib.rs",
        "crates/ui/aura-ui/src/x.rs",
    ] {
        let repo = web_harness();
        repo.merge_entry_changing(&[file]);
        let (ok, calls, out) = repo.check_output("build", &[RECORD]);
        assert!(ok, "{file}: {out}");
        let (last, before) = calls.split_last().unwrap();
        assert_eq!(last, WASM_LINT, "{file}: {calls:?}");
        assert!(
            before.last().is_some_and(|call| call.starts_with("build ")),
            "{file}: {calls:?}"
        );
    }
}

#[test]
fn other_crates_and_the_test_check_lint_nothing_for_wasm32() {
    let cases = [
        ("build", "crates/app/src/lib.rs"),
        ("test", "crates/ui/aura-ui/src/lib.rs"),
    ];
    for (check, file) in cases {
        let repo = web_harness();
        repo.merge_entry_changing(&[file]);
        let (ok, calls, out) = repo.check_output(check, &[RECORD]);
        assert!(ok, "{check} {file}: {out}");
        assert!(
            calls.iter().all(|call| !call.contains("--target")),
            "{check} {file}: {calls:?}"
        );
    }
}

#[test]
fn a_missing_target_is_added_with_rustup_before_the_lint() {
    let repo = web_harness();
    repo.merge_entry_changing(&["crates/ui/aura-ui/src/lib.rs"]);
    let (ok, calls, out) = repo.check_output("build", &[RECORD, ("QUEUE_CHECK_NO_WASM", "1")]);
    assert!(ok, "{out}");
    let n = calls.len();
    assert!(n >= 2, "{calls:?}");
    assert_eq!(
        calls[n - 2..],
        ["rustup target add wasm32-unknown-unknown", WASM_LINT],
        "{calls:?}"
    );
}

#[test]
fn a_target_rustup_cannot_add_exits_127_as_the_runners_trouble() {
    let repo = web_harness();
    repo.merge_entry_changing(&["crates/ui/aura-ui/src/lib.rs"]);
    let env = [RECORD, ("QUEUE_CHECK_NO_WASM", "unaddable")];
    let (code, calls, out) = repo.check_status("build", &env);
    assert_eq!(code, Some(127), "{out}");
    assert!(!calls.iter().any(|call| call == WASM_LINT), "{calls:?}");
    assert!(out.contains("rustup couldn't add it"), "{out}");
}
