//! `.aura/queue-check.sh`: the merge queue runs the build and test of
//! each project an entry changes, the harness in `repos/aura-harness`, the
//! gateway in `repos/aura-gateway`, aura-db in `repos/aura-db`, zui in
//! `repos/zui` and aura-billing in `repos/aura-billing`, and all of them
//! when it can't tell (docs/monorepo.md).
//!
//! A case names files as before the `repos/` move, `gateway/...`,
//! `aura-db/...`, `zui/...` and `aura-billing/...` for those projects and
//! the rest for the harness, and [`at`] puts them where they are now; `top:` names a file at the top.
//!
//! Within the harness, only the crates an entry changes and those that
//! depend on them are checked, under nextest when it's installed.
//!
//! Each case builds a small repo whose HEAD is a `--no-ff` merge, as the
//! queue's trial merge is, with a stub `cargo` on `PATH` that records how
//! it was called. The stub answers `cargo tree` from files the case
//! writes (`.members`, `.dependents`) and fails it without them, has
//! nextest only when `QUEUE_CHECK_STUB_NEXTEST` is set, and fails one
//! build with the text of the file `QUEUE_CHECK_FAIL_ONCE` names. Its
//! `cargo fmt` passes unrecorded, fails as a cargo without rustfmt does
//! under `QUEUE_CHECK_NO_RUSTFMT`, and is the real one under
//! `QUEUE_CHECK_REAL_FMT`.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

const STUB_CARGO: &str = r#"#!/bin/sh
case "$1" in
  tree)
    [ -f .members ] || exit 101
    case " $* " in *" --depth 0 "*) cat .members; exit 0 ;; esac
    prev=
    for a in "$@"; do
      if [ "$prev" = -i ]; then
        echo "$a v0.1.0"
        grep "^$a " .dependents 2>/dev/null | cut -d' ' -f2- | tr ' ' '\n'
      fi
      prev=$a
    done
    exit 0 ;;
  nextest) if [ "$2" = --version ]; then [ -n "$QUEUE_CHECK_STUB_NEXTEST" ]; exit $?; fi ;;
  fmt)
    [ -n "$QUEUE_CHECK_NO_RUSTFMT" ] && { echo "error: no such command: \`fmt\`" >&2; exit 101; }
    [ -n "$QUEUE_CHECK_REAL_FMT" ] && { export PATH="${PATH#*:}"; exec cargo "$@"; }
    exit 0 ;;
  build)
    if [ -n "$QUEUE_CHECK_FAIL_ONCE" ] && [ -f "$QUEUE_CHECK_FAIL_ONCE" ]; then
      echo "$@" >> "$CARGO_CALLS"; cat "$QUEUE_CHECK_FAIL_ONCE"; rm -f "$QUEUE_CHECK_FAIL_ONCE"; exit 101
    fi ;;
esac
echo "$@" >> "$CARGO_CALLS"
[ -z "$CARGO_DB_URLS" ] || echo "${AURA_DB_TEST_URL:-unset} ${DATABASE_URL:-unset}" >> "$CARGO_DB_URLS"
"#;
const HARNESS_TEST: &str = "test --workspace";

/// Where the harness is, from the top.
const HARNESS: &str = "repos/aura-harness";

/// Where `file`, named as before the `repos/` move, is now: `gateway/`,
/// `aura-db/`, `zui/` and `aura-billing/` under `repos/`, `top:` and
/// `.aura/` at the top, the rest in the harness.
fn at(file: &str) -> String {
    if let Some(rest) = file.strip_prefix("top:") {
        rest.to_string()
    } else if file.starts_with(".aura/") {
        file.to_string()
    } else if let Some(rest) = file.strip_prefix("gateway/") {
        format!("repos/aura-gateway/{rest}")
    } else if let Some(rest) = file.strip_prefix("aura-db/") {
        format!("repos/aura-db/{rest}")
    } else if let Some(rest) = file.strip_prefix("zui/") {
        format!("repos/zui/{rest}")
    } else if file.starts_with("aura-billing/") {
        format!("repos/{file}")
    } else {
        format!("{HARNESS}/{file}")
    }
}
const GATEWAY_TEST: &str = "test --manifest-path repos/aura-gateway/Cargo.toml --workspace";

/// A repo with `scripts/queue-check.sh`, a harness file and a gateway
/// manifest when `with_gateway`, on `main`.
pub(crate) struct Repo {
    dir: tempfile::TempDir,
}

impl Repo {
    pub(crate) fn new(with_gateway: bool) -> Self {
        let dir = tempfile::tempdir().unwrap();
        let repo = Self { dir };
        repo.git(&["init", "-q", "-b", "main"]);
        let script = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../.aura/queue-check.sh");
        repo.write(
            "top:.aura/queue-check.sh",
            &fs::read_to_string(script).unwrap(),
        );
        let postgres = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../.aura/queue-postgres.sh");
        repo.write(
            "top:.aura/queue-postgres.sh",
            &fs::read_to_string(postgres).unwrap(),
        );
        repo.write("src/lib.rs", "// harness\n");
        if with_gateway {
            repo.write("gateway/Cargo.toml", "[workspace]\n");
        }
        repo.commit("base");
        repo
    }

    pub(crate) fn path(&self) -> &Path {
        self.dir.path()
    }

    pub(crate) fn git(&self, args: &[&str]) {
        let out = Command::new("git")
            .args([
                "-c",
                "user.name=t",
                "-c",
                "user.email=t@t",
                "-c",
                "commit.gpgsign=false",
            ])
            .args(args)
            .current_dir(self.path())
            .output()
            .unwrap();
        assert!(
            out.status.success(),
            "git {args:?}: {}",
            String::from_utf8_lossy(&out.stderr)
        );
    }

    pub(crate) fn write(&self, file: &str, text: &str) {
        let path = self.path().join(at(file));
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, text).unwrap();
    }

    pub(crate) fn commit(&self, message: &str) {
        self.git(&["add", "-A"]);
        self.git(&["commit", "-q", "-m", message]);
    }

    /// Make HEAD a `--no-ff` merge of a branch that changes `files`, as
    /// the queue's trial merge of an entry is.
    pub(crate) fn merge_entry_changing(&self, files: &[&str]) {
        self.merge_named_entry("entry", files);
    }

    /// [`Self::merge_entry_changing`] with the entry on branch `name`,
    /// made from `main` as it is now.
    fn merge_named_entry(&self, name: &str, files: &[&str]) {
        self.git(&["checkout", "-q", "-b", name]);
        for file in files {
            self.write(file, &format!("changed by {name}\n"));
        }
        self.commit(name);
        self.git(&["checkout", "-q", "main"]);
        self.git(&["merge", "-q", "--no-ff", "--no-edit", name]);
    }

    /// Make the repo a workspace of `members`, `(name, folder)` with `""`
    /// for the root package, where each `(crate, dependents)` of
    /// `dependents` lists who depends on that crate. Untracked, as the
    /// stub's answers only.
    pub(crate) fn workspace(&self, members: &[(&str, &str)], dependents: &[(&str, &str)]) {
        let root = self.path().join(HARNESS).canonicalize().unwrap();
        let listed: String = members
            .iter()
            .map(|(name, dir)| {
                let at = if dir.is_empty() {
                    root.display().to_string()
                } else {
                    root.join(dir).display().to_string()
                };
                format!("{name} v0.1.0 ({at})\n")
            })
            .collect();
        fs::write(root.join(".members"), listed).unwrap();
        let deps: String = dependents
            .iter()
            .map(|(name, by)| format!("{name} {by}\n"))
            .collect();
        fs::write(root.join(".dependents"), deps).unwrap();
        fs::write(
            self.path().join(".git/info/exclude"),
            ".members\n.dependents\n",
        )
        .unwrap();
    }

    /// The commit HEAD is at.
    fn head(&self) -> String {
        let out = Command::new("git")
            .args(["rev-parse", "HEAD"])
            .current_dir(self.path())
            .output()
            .unwrap();
        String::from_utf8(out.stdout).unwrap().trim().to_string()
    }

    /// Run the script with `check`; its exit status and the cargo calls.
    fn check(&self, check: &str) -> (bool, Vec<String>) {
        self.check_with(check, &[])
    }

    /// [`Self::check`] with `env` set too.
    pub(crate) fn check_with(&self, check: &str, env: &[(&str, &str)]) -> (bool, Vec<String>) {
        let (ok, calls, _) = self.check_output(check, env);
        (ok, calls)
    }

    /// [`Self::check_with`], also returning what the script printed.
    pub(crate) fn check_output(
        &self,
        check: &str,
        env: &[(&str, &str)],
    ) -> (bool, Vec<String>, String) {
        let (code, calls, stdout) = self.check_status(check, env);
        (code == Some(0), calls, stdout)
    }

    /// [`Self::check_output`] with the script's exit code.
    pub(crate) fn check_status(
        &self,
        check: &str,
        env: &[(&str, &str)],
    ) -> (Option<i32>, Vec<String>, String) {
        let bin = self.path().join(".stub-bin");
        fs::create_dir_all(&bin).unwrap();
        let cargo = bin.join("cargo");
        fs::write(&cargo, STUB_CARGO).unwrap();
        make_executable(&cargo);
        let calls: PathBuf = self.path().join(".cargo-calls");
        let _ = fs::remove_file(&calls);
        let path = format!(
            "{}:{}",
            bin.display(),
            std::env::var("PATH").unwrap_or_default()
        );
        let out = Command::new("bash")
            .arg(".aura/queue-check.sh")
            .arg(check)
            .current_dir(self.path())
            .env("PATH", path)
            .env("CARGO_CALLS", &calls)
            // Run under the queue, these tests inherit its variables: the
            // case decides them.
            .env_remove("AURA_QUEUE_BASE")
            .env_remove("AURA_QUEUE_SELECT")
            .env_remove("AURA_QUEUE_BATCH")
            .env_remove("AURA_QUEUE_NEXTEST")
            .env_remove("AURA_QUEUE_FMT")
            .env_remove("AURA_QUEUE_TESTS")
            .env_remove("AURA_QUEUE_TIP")
            .env_remove("QUEUE_CHECK_STUB_NEXTEST")
            .env_remove("QUEUE_CHECK_NO_RUSTFMT")
            .env_remove("QUEUE_CHECK_REAL_FMT")
            .env_remove("QUEUE_CHECK_FAIL_ONCE")
            .env_remove("CARGO_DB_URLS")
            .env_remove("AURA_DB_TEST_URL")
            .env_remove("DATABASE_URL")
            // No real container engine: a case that wants one stubs it.
            .env("AURA_QUEUE_CONTAINER", "none")
            .envs(env.iter().copied())
            .output()
            .unwrap();
        let calls = fs::read_to_string(&calls).unwrap_or_default();
        (
            out.status.code(),
            calls.lines().map(str::to_string).collect(),
            String::from_utf8_lossy(&out.stdout).into_owned(),
        )
    }
}

#[cfg(unix)]
pub(crate) fn make_executable(path: &Path) {
    use std::os::unix::fs::PermissionsExt;
    fs::set_permissions(path, fs::Permissions::from_mode(0o755)).unwrap();
}

#[cfg(not(unix))]
pub(crate) fn make_executable(_: &Path) {}

#[test]
fn an_entry_runs_the_checks_of_the_projects_it_changes() {
    let cases: [(&[&str], &[&str]); 3] = [
        (&["src/lib.rs"], &[HARNESS_TEST]),
        (&["gateway/src/main.rs"], &[GATEWAY_TEST]),
        (
            &["src/lib.rs", "gateway/src/main.rs"],
            &[HARNESS_TEST, GATEWAY_TEST],
        ),
    ];
    for (files, expected) in cases {
        let repo = Repo::new(true);
        repo.merge_entry_changing(files);
        let (ok, calls) = repo.check("test");
        assert!(ok, "{files:?}");
        assert_eq!(calls, expected, "{files:?}");
    }
}

#[test]
fn without_a_merge_to_compare_both_checks_run() {
    let repo = Repo::new(true);
    let (ok, calls) = repo.check("build");
    assert!(ok);
    assert_eq!(
        calls,
        [
            "build --lib --bins --tests --examples --workspace",
            "build --lib --bins --tests --examples --manifest-path repos/aura-gateway/Cargo.toml --workspace"
        ]
    );
}

#[test]
fn the_gateway_check_waits_for_the_gateway() {
    let repo = Repo::new(false);
    repo.merge_entry_changing(&["gateway/README.md"]);
    let (ok, calls) = repo.check("test");
    assert!(ok);
    assert!(calls.is_empty(), "{calls:?}");
}

#[test]
fn an_unknown_check_is_refused() {
    let repo = Repo::new(true);
    let (ok, calls) = repo.check("deploy");
    assert!(!ok);
    assert!(calls.is_empty());
}

#[test]
fn a_batch_runs_the_checks_of_every_entry_in_it() {
    // Entry 1 changes the gateway, entry 2 only the harness; the batch is
    // tested at the merge of entry 2, whose first parent is entry 1's
    // merge, not the target.
    let repo = Repo::new(true);
    let target = repo.head();
    repo.merge_named_entry("e1", &["gateway/src/main.rs"]);
    repo.merge_named_entry("e2", &["src/lib.rs"]);
    let (ok, calls) = repo.check_with("test", &[("AURA_QUEUE_BASE", &target)]);
    assert!(ok);
    assert_eq!(calls, [HARNESS_TEST, GATEWAY_TEST]);

    // Without the base, only the last entry's project is seen.
    let (_, alone) = repo.check("test");
    assert_eq!(alone, [HARNESS_TEST]);
}

#[test]
fn a_batch_runs_every_test_and_a_single_entry_stops_at_the_first_failure() {
    let repo = harness();
    repo.merge_entry_changing(&["crates/app/src/lib.rs", "gateway/src/main.rs"]);
    let batch = [("AURA_QUEUE_BATCH", "1")];
    let (_, calls) = repo.check_with("test", &batch);
    assert_eq!(
        calls,
        [
            "test --no-fail-fast -p app -p aura",
            "test --no-fail-fast --manifest-path repos/aura-gateway/Cargo.toml --workspace",
        ]
    );
    let nextest = [("AURA_QUEUE_BATCH", "1"), ("QUEUE_CHECK_STUB_NEXTEST", "1")];
    let (_, calls) = repo.check_with("test", &nextest);
    assert_eq!(
        calls[0],
        "nextest run --no-tests=pass --no-fail-fast -p app -p aura"
    );
    // One entry: fail fast, as before; a build never takes the flag.
    let (_, calls) = repo.check("test");
    assert_eq!(calls[0], "test -p app -p aura");
    let (_, calls) = repo.check_with("build", &batch);
    assert!(
        calls.iter().all(|call| !call.contains("fail-fast")),
        "{calls:?}"
    );
}

#[test]
fn a_base_it_cannot_read_runs_both_checks() {
    let repo = Repo::new(true);
    repo.merge_entry_changing(&["src/lib.rs"]);
    let (ok, calls) = repo.check_with("test", &[("AURA_QUEUE_BASE", "no-such-commit")]);
    assert!(ok);
    assert_eq!(calls, [HARNESS_TEST, GATEWAY_TEST]);
}

/// A harness of a core crate, a UI crate on it, an app on both and the
/// root package on the app; only `ui` keeps doctests.
fn harness() -> Repo {
    let repo = Repo::new(true);
    repo.write("crates/core/src/lib.rs", "//\n");
    repo.write("crates/core/Cargo.toml", "[lib]\ndoctest = false\n");
    repo.write("crates/ui/src/lib.rs", "//\n");
    repo.write("crates/ui/Cargo.toml", "[package]\n");
    repo.write("crates/app/src/lib.rs", "//\n");
    repo.write("crates/app/Cargo.toml", "[lib]\ndoctest = false\n");
    // As the real root package does, its library keeps no doctests.
    repo.write(
        "Cargo.toml",
        "[package]\nname = \"aura\"\n\n[lib]\ndoctest = false\n",
    );
    repo.commit("crates");
    repo.workspace(
        &[
            ("aura", ""),
            ("core", "crates/core"),
            ("ui", "crates/ui"),
            ("app", "crates/app"),
        ],
        &[("core", "ui app aura"), ("ui", "app aura"), ("app", "aura")],
    );
    repo
}

#[test]
fn a_crate_change_tests_that_crate_and_what_depends_on_it() {
    let cases: [(&[&str], &str); 4] = [
        (&["crates/app/src/lib.rs"], "test -p app -p aura"),
        (&["crates/ui/src/x.rs"], "test -p app -p aura -p ui"),
        (&["src/main.rs", "tests/it/x.rs"], "test -p aura"),
        (&["crates/core/src/lib.rs"], HARNESS_TEST),
    ];
    for (files, expected) in cases {
        let repo = harness();
        repo.merge_entry_changing(files);
        let (ok, calls) = repo.check("test");
        assert!(ok, "{files:?}");
        assert_eq!(
            calls,
            [expected],
            "{files:?}: every member is {HARNESS_TEST}"
        );
    }
    let repo = harness();
    repo.merge_entry_changing(&["crates/app/src/lib.rs"]);
    assert_eq!(
        repo.check("build").1,
        ["build --lib --bins --tests --examples -p app -p aura"]
    );
}

#[test]
fn what_every_crate_builds_with_or_a_file_of_none_tests_everything() {
    for file in [
        "Cargo.lock",
        "Cargo.toml",
        "rust-toolchain.toml",
        "evals/x.json",
    ] {
        let repo = harness();
        repo.merge_entry_changing(&[file, "crates/app/src/lib.rs"]);
        assert_eq!(repo.check("test").1, [HARNESS_TEST], "{file}");
    }
}

#[test]
fn docs_and_plans_test_nothing_in_the_harness() {
    let repo = harness();
    repo.merge_entry_changing(&["docs/x.md", "README.md", ".aura/plans/x.md"]);
    let (ok, calls) = repo.check("test");
    assert!(ok);
    assert!(calls.is_empty(), "{calls:?}");
    // A crate's own README is the crate's.
    let repo = harness();
    repo.merge_entry_changing(&["crates/app/README.md"]);
    assert_eq!(repo.check("test").1, ["test -p app -p aura"]);
}

#[test]
fn without_a_workspace_to_read_or_with_selection_off_everything_is_tested() {
    let repo = Repo::new(true);
    repo.merge_entry_changing(&["src/lib.rs"]);
    assert_eq!(repo.check("test").1, [HARNESS_TEST], "cargo tree failed");
    let repo = harness();
    repo.merge_entry_changing(&["crates/app/src/lib.rs"]);
    let (_, calls) = repo.check_with("test", &[("AURA_QUEUE_SELECT", "0")]);
    assert_eq!(calls, [HARNESS_TEST]);
}

mod billing;
mod build;
mod format;
mod fragments;
mod projects;
mod scripts;
mod zui;
