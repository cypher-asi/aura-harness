//! The checks of zui, the UI component framework in `repos/zui`: its own
//! build or test, the harness crates that use it once the harness does,
//! and the fragment check for its changelog alone.

use super::*;

/// What zui's test check runs.
const ZUI_TEST: &str = "test --manifest-path repos/zui/Cargo.toml --workspace";
const FRAGMENT_TEST: &str = "test -p aura --test it changelog_fragments::";

/// A repo with zui beside a harness that doesn't use it yet.
fn harness_beside_zui() -> Repo {
    let repo = Repo::new(true);
    repo.write("zui/Cargo.toml", "[workspace]\n");
    repo.commit("zui");
    repo
}

/// A harness whose `ui` crate depends on zui and the root package on
/// `ui`; `store` doesn't reach it.
fn harness_using_zui() -> Repo {
    let repo = Repo::new(true);
    repo.write("zui/Cargo.toml", "[workspace]\n");
    repo.write("Cargo.lock", "[[package]]\nname = \"zui\"\n");
    for dir in ["crates/store", "crates/ui"] {
        repo.write(&format!("{dir}/src/lib.rs"), "//\n");
        repo.write(&format!("{dir}/Cargo.toml"), "[lib]\ndoctest = false\n");
    }
    repo.write(
        "Cargo.toml",
        "[package]\nname = \"aura\"\n\n[lib]\ndoctest = false\n",
    );
    repo.commit("the harness depends on zui");
    repo.workspace(
        &[("aura", ""), ("store", "crates/store"), ("ui", "crates/ui")],
        &[("zui", "ui aura"), ("store", "aura"), ("ui", "aura")],
    );
    repo
}

#[test]
fn a_zui_change_runs_its_own_check_and_waits_for_it() {
    let repo = Repo::new(true);
    repo.merge_entry_changing(&["zui/README.md"]);
    let (ok, calls, out) = repo.check_output("test", &[]);
    assert!(ok);
    assert!(calls.is_empty(), "no zui yet: {calls:?}");
    assert!(out.contains("zui: no repos/zui/Cargo.toml yet"), "{out}");

    let repo = harness_beside_zui();
    repo.merge_entry_changing(&["zui/crates/zui/src/lib.rs"]);
    let (ok, calls) = repo.check("test");
    assert!(ok);
    assert_eq!(calls, [ZUI_TEST], "the harness doesn't use it yet");
    assert_eq!(
        repo.check("build").1,
        ["build --lib --bins --tests --examples --manifest-path repos/zui/Cargo.toml --workspace"]
    );
}

#[test]
fn a_zui_change_checks_its_formatting_first() {
    let repo = harness_beside_zui();
    repo.merge_entry_changing(&["zui/crates/zui/src/lib.rs"]);
    let (_, _, out) = repo.check_output("test", &[]);
    assert!(
        out.contains("zui: cargo fmt --all --manifest-path repos/zui/Cargo.toml -- --check"),
        "{out}"
    );
    let (_, _, out) = repo.check_output("test", &[("AURA_QUEUE_FMT", "0")]);
    assert!(!out.contains("zui: cargo fmt"), "{out}");
    let (code, calls, _) = repo.check_status("test", &[("QUEUE_CHECK_NO_RUSTFMT", "1")]);
    assert_ne!(code, Some(0), "a failed format check fails the entry");
    assert!(calls.is_empty(), "nothing is built after it: {calls:?}");
}

#[test]
fn a_zui_change_checks_only_the_harness_crates_that_use_it() {
    let repo = harness_using_zui();
    repo.merge_entry_changing(&["zui/crates/zui/src/lib.rs"]);
    let (ok, calls) = repo.check("test");
    assert!(ok);
    assert_eq!(
        calls,
        ["test -p aura -p ui", ZUI_TEST],
        "`store` doesn't build with zui"
    );
}

#[test]
fn a_zui_fragment_runs_only_the_fragment_check() {
    for files in [&["zui/changelog.d/x.md"][..], &["zui/CHANGELOG.md"][..]] {
        for repo in [harness_beside_zui(), harness_using_zui()] {
            repo.merge_entry_changing(files);
            let (ok, calls) = repo.check("test");
            assert!(ok, "{files:?}");
            assert_eq!(calls, [FRAGMENT_TEST], "{files:?}");
        }
    }
}

#[test]
fn the_toolchain_pin_runs_zuis_check_too() {
    let repo = harness_beside_zui();
    repo.merge_entry_changing(&["top:rust-toolchain.toml"]);
    let (_, calls) = repo.check("test");
    assert_eq!(calls, [HARNESS_TEST, GATEWAY_TEST, ZUI_TEST]);
}
