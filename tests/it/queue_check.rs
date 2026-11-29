//! `scripts/queue-check.sh`: the merge queue runs the build and test of
//! each project an entry changes, the harness at the root and the gateway
//! in `gateway/`, and both when it can't tell (docs/monorepo.md).
//!
//! Each case builds a small repo whose HEAD is a `--no-ff` merge, as the
//! queue's trial merge is, with a stub `cargo` on `PATH` that records how
//! it was called.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

const STUB_CARGO: &str = "#!/bin/sh\necho \"$@\" >> \"$CARGO_CALLS\"\n";
const HARNESS_TEST: &str = "test --workspace";
const GATEWAY_TEST: &str = "test --manifest-path gateway/Cargo.toml --workspace";

/// A repo with `scripts/queue-check.sh`, a harness file and a gateway
/// manifest when `with_gateway`, on `main`.
struct Repo {
    dir: tempfile::TempDir,
}

impl Repo {
    fn new(with_gateway: bool) -> Self {
        let dir = tempfile::tempdir().unwrap();
        let repo = Self { dir };
        repo.git(&["init", "-q", "-b", "main"]);
        let script = Path::new(env!("CARGO_MANIFEST_DIR")).join("scripts/queue-check.sh");
        repo.write(
            "scripts/queue-check.sh",
            &fs::read_to_string(script).unwrap(),
        );
        repo.write("src/lib.rs", "// harness\n");
        if with_gateway {
            repo.write("gateway/Cargo.toml", "[workspace]\n");
        }
        repo.commit("base");
        repo
    }

    fn path(&self) -> &Path {
        self.dir.path()
    }

    fn git(&self, args: &[&str]) {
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

    fn write(&self, file: &str, text: &str) {
        let path = self.path().join(file);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, text).unwrap();
    }

    fn commit(&self, message: &str) {
        self.git(&["add", "-A"]);
        self.git(&["commit", "-q", "-m", message]);
    }

    /// Make HEAD a `--no-ff` merge of a branch that changes `files`, as
    /// the queue's trial merge of an entry is.
    fn merge_entry_changing(&self, files: &[&str]) {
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
    fn check_with(&self, check: &str, env: &[(&str, &str)]) -> (bool, Vec<String>) {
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
        let status = Command::new("bash")
            .arg("scripts/queue-check.sh")
            .arg(check)
            .current_dir(self.path())
            .env("PATH", path)
            .env("CARGO_CALLS", &calls)
            .env_remove("AURA_QUEUE_BASE")
            .envs(env.iter().copied())
            .status()
            .unwrap();
        let calls = fs::read_to_string(&calls).unwrap_or_default();
        (
            status.success(),
            calls.lines().map(str::to_string).collect(),
        )
    }
}

#[cfg(unix)]
fn make_executable(path: &Path) {
    use std::os::unix::fs::PermissionsExt;
    fs::set_permissions(path, fs::Permissions::from_mode(0o755)).unwrap();
}

#[cfg(not(unix))]
fn make_executable(_: &Path) {}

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
            "build --workspace",
            "build --manifest-path gateway/Cargo.toml --workspace"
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
fn a_base_it_cannot_read_runs_both_checks() {
    let repo = Repo::new(true);
    repo.merge_entry_changing(&["src/lib.rs"]);
    let (ok, calls) = repo.check_with("test", &[("AURA_QUEUE_BASE", "no-such-commit")]);
    assert!(ok);
    assert_eq!(calls, [HARNESS_TEST, GATEWAY_TEST]);
}
