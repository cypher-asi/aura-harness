//! The format check: `cargo fmt --all -- --check` in the harness, before
//! anything is built. It fails on misformatted files an entry brings,
//! naming them, notes those the target already has, and exits 127 (the
//! runner's trouble) without rustfmt.
//!
//! The cases that format for real run the machine's rustfmt on a
//! one-crate harness; they say so and pass where it isn't installed.

use super::*;

const MISFORMATTED: &str = "pub fn  answer( )->u32{42}\n";
const CLEAN: &str = "pub fn answer() -> u32 {\n    42\n}\n";
const REAL_FMT: (&str, &str) = ("QUEUE_CHECK_REAL_FMT", "1");
const NO_RUSTFMT: (&str, &str) = ("QUEUE_CHECK_NO_RUSTFMT", "1");
const HARNESS_BUILD: &str = "build --all-targets --workspace";

/// Whether this machine's cargo has rustfmt; says so when it hasn't.
fn has_rustfmt() -> bool {
    let found = Command::new("cargo")
        .args(["fmt", "--version"])
        .output()
        .is_ok_and(|out| out.status.success());
    if !found {
        eprintln!("rustfmt is not installed: skipping a case that formats for real");
    }
    found
}

/// A harness of one crate, `aura`, whose `src/lib.rs` says `lib`, with
/// the repo's toolchain pin at the top.
fn crate_harness(lib: &str) -> Repo {
    let repo = Repo::new(false);
    let pin = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../rust-toolchain.toml");
    repo.write("top:rust-toolchain.toml", &fs::read_to_string(pin).unwrap());
    repo.write(
        "Cargo.toml",
        "[package]\nname = \"aura\"\nversion = \"0.1.0\"\nedition = \"2021\"\n",
    );
    repo.write("src/lib.rs", lib);
    repo.commit("crate");
    repo
}

/// Make HEAD a `--no-ff` merge of an entry writing `files`, `(file, text)`.
fn merge_entry_writing(repo: &Repo, files: &[(&str, &str)]) {
    repo.git(&["checkout", "-q", "-b", "entry"]);
    for (file, text) in files {
        repo.write(file, text);
    }
    repo.commit("entry");
    repo.git(&["checkout", "-q", "main"]);
    repo.git(&["merge", "-q", "--no-ff", "--no-edit", "entry"]);
}

#[test]
fn a_misformatted_entry_fails_before_anything_is_built_naming_its_files() {
    if !has_rustfmt() {
        return;
    }
    let repo = crate_harness(CLEAN);
    merge_entry_writing(&repo, &[("src/lib.rs", MISFORMATTED)]);
    for check in ["build", "test"] {
        let (code, calls, out) = repo.check_status(check, &[REAL_FMT]);
        assert_eq!(code, Some(1), "{check}: {out}");
        assert!(calls.is_empty(), "{check}: built anyway: {calls:?}");
        let end: Vec<&str> = out.lines().rev().take(3).collect();
        assert!(end[2].contains("formatting check failed"), "{check}: {out}");
        assert_eq!(end[1], "  repos/aura-harness/src/lib.rs", "{check}: {out}");
        assert!(end[0].contains("cargo fmt --all"), "{check}: {out}");
    }
}

#[test]
fn a_clean_entry_passes_the_format_check_and_is_built() {
    if !has_rustfmt() {
        return;
    }
    let repo = crate_harness(MISFORMATTED);
    merge_entry_writing(&repo, &[("src/lib.rs", CLEAN)]);
    let (code, calls, out) = repo.check_status("build", &[REAL_FMT]);
    assert_eq!(code, Some(0), "{out}");
    assert!(
        out.contains("queue-check: harness: cargo fmt --all -- --check"),
        "{out}"
    );
    assert!(!out.contains("note: fmt"), "{out}");
    assert_eq!(calls, [HARNESS_BUILD]);
}

#[test]
fn the_targets_own_misformatted_files_are_noted_not_charged() {
    if !has_rustfmt() {
        return;
    }
    let repo = crate_harness(&format!("mod other;\n{MISFORMATTED}"));
    repo.write("src/other.rs", CLEAN);
    repo.commit("other");
    merge_entry_writing(&repo, &[("src/other.rs", "pub fn other() {}\n")]);
    let (code, calls, out) = repo.check_status("test", &[REAL_FMT]);
    assert_eq!(code, Some(0), "{out}");
    assert!(
        out.contains("queue-check: note: fmt: the target already has 1 misformatted file(s)"),
        "{out}"
    );
    assert!(out.contains("repos/aura-harness/src/lib.rs"), "{out}");
    assert_eq!(calls, [HARNESS_TEST]);

    // When it can't tell what the entry brings, every file is its own.
    let unknown = [REAL_FMT, ("AURA_QUEUE_BASE", "no-such-commit")];
    let (code, calls, out) = repo.check_status("test", &unknown);
    assert_eq!(code, Some(1), "{out}");
    assert!(out.contains("formatting check failed"), "{out}");
    assert!(calls.is_empty(), "{calls:?}");
}

#[test]
fn an_entry_changing_the_formatter_config_owns_every_misformatted_file() {
    if !has_rustfmt() {
        return;
    }
    let repo = crate_harness(MISFORMATTED);
    merge_entry_writing(&repo, &[("rustfmt.toml", "edition = \"2021\"\n")]);
    let (code, _, out) = repo.check_status("build", &[REAL_FMT]);
    assert_eq!(code, Some(1), "{out}");
    assert!(out.contains("  repos/aura-harness/src/lib.rs"), "{out}");
}

#[test]
fn without_rustfmt_the_check_stops_as_the_runners_trouble() {
    let repo = Repo::new(false);
    repo.merge_entry_changing(&["src/lib.rs"]);
    let (code, calls, out) = repo.check_status("build", &[NO_RUSTFMT]);
    assert_eq!(code, Some(127), "{out}");
    assert!(calls.is_empty(), "{calls:?}");
    assert!(out.contains("rustfmt is not installed"), "{out}");
    assert!(out.contains("rustup component add rustfmt"), "{out}");
}

// Exercise the real format functions with the actual toolchain, not the
// queue fixture's stubs (which are rewritten between phases).
#[cfg(target_os = "linux")]
#[test]
fn a_seeded_clean_result_is_single_use_and_only_for_unchanged_inputs() {
    if !has_rustfmt() || !Path::new("/usr/bin/sha256sum").exists() {
        return;
    }
    let repo = crate_harness(CLEAN);
    repo.git(&["update-ref", "refs/aura/hub-head", "HEAD"]);
    let base = repo.head();
    let helper = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../.aura/format_inputs.rs");
    repo.write(
        ".aura/format_inputs.rs",
        &fs::read_to_string(helper).unwrap(),
    );
    let scratch = tempfile::tempdir().unwrap();
    let run = |phase: &str, success: bool, hit: bool| {
        let output = Command::new("bash")
            .args(["-euc", r#"source <(sed -n '/^misformatted()/,/^# Whether the file-size check/p' ../../.aura/queue-check.sh)
                check=$1; fmt_files=all; HARNESS_DIR=repos/aura-harness; FMT_LISTED=10; check_format"#, "gate", phase])
            .env("AURA_SEEDED_CHECK_DIR", scratch.path())
            .env("AURA_QUEUE_BASE", &base)
            .env_remove("RUSTFMT")
            .current_dir(repo.path().join(HARNESS))
            .output().unwrap();
        let log = String::from_utf8_lossy(&output.stdout);
        assert_eq!(output.status.success(), success, "{output:?}");
        assert_eq!(log.contains("fmt cache hit"), hit, "{output:?}");
    };
    run("build", true, false);
    run("test", true, true);
    run("test", true, false);
    run("build", true, false);
    fs::write(scratch.path().join("format.clean"), b"corrupt").unwrap();
    run("test", true, false);
    run("build", true, false);
    repo.write("gateway/new.rs", "// sibling input\n");
    run("test", true, false);
    run("build", true, false);
    repo.write("rustfmt.toml", "max_width = 85\n");
    run("test", true, false);
    run("build", true, false);
    repo.write("src/lib.rs", MISFORMATTED);
    run("test", false, false);
    run("build", false, false);
    assert!(!scratch.path().join("format.clean").exists());
}

/// A case the format check skips: the file an entry changes, the one
/// variable set, and the cargo calls the check makes.
struct Skipped {
    file: &'static str,
    env: Option<(&'static str, &'static str)>,
    calls: &'static [&'static str],
}

#[test]
fn the_format_check_is_skipped_when_off_in_a_diagnosis_or_for_docs() {
    let cases = [
        Skipped {
            file: "src/lib.rs",
            env: Some(("AURA_QUEUE_FMT", "0")),
            calls: &[HARNESS_TEST],
        },
        Skipped {
            file: "src/lib.rs",
            env: Some(("AURA_QUEUE_TESTS", "tests::one")),
            calls: &["test --workspace -- --exact tests::one"],
        },
        Skipped {
            file: "docs/notes.md",
            env: None,
            calls: &[],
        },
    ];
    for Skipped { file, env, calls } in cases {
        let repo = Repo::new(false);
        repo.merge_entry_changing(&[file]);
        let env: Vec<(&str, &str)> = env.into_iter().chain([NO_RUSTFMT]).collect();
        let (code, made, out) = repo.check_status("test", &env);
        assert_eq!(code, Some(0), "{file} {env:?}: {out}");
        assert_eq!(made, calls, "{file} {env:?}");
    }
}
