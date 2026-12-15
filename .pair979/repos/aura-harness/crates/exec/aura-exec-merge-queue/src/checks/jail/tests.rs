#![allow(clippy::unwrap_used, clippy::expect_used)]

use super::unit::{Step, PROPERTIES};
use super::*;
use crate::checks::{run_check_in, CheckLimits, BATCH_ENV};

fn env(pairs: &[(&str, &str)]) -> Vec<(String, String)> {
    pairs
        .iter()
        .map(|(name, value)| ((*name).to_string(), (*value).to_string()))
        .collect()
}

fn value<'a>(env: &'a [(String, String)], name: &str) -> Option<&'a str> {
    lookup(env, name)
}

#[test]
fn each_tree_and_cache_gets_its_own_folder_in_its_repositorys() {
    let jail = CheckJail::system();
    let a = jail.layout(
        Path::new("/home/boxd/repo/.git"),
        Path::new("/home/boxd/q/worktree"),
        Some("/home/boxd/q/cargo-target"),
    );
    let b = jail.layout(
        Path::new("/home/boxd/repo/.git"),
        Path::new("/home/boxd/q/preship-0"),
        Some("/home/boxd/q/cargo-target-preship-0"),
    );
    assert_eq!(a.ns, b.ns, "one repository, one folder");
    assert!(a.ns.starts_with("/var/lib/aura-build/checks"));
    assert_eq!(a.source, a.ns.join("source"));
    assert_eq!(a.work, a.ns.join("work"));
    assert!(a.tree.starts_with(a.work.join("trees")));
    assert!(a.target.starts_with(a.work.join("targets")));
    assert_ne!(a.tree, b.tree);
    assert_ne!(a.target, b.target);
    assert!(!a.tree.starts_with("/home"), "nothing of the node's home");
}

#[test]
fn a_check_gets_nothing_of_the_nodes_environment_and_runs_offline() {
    let jail = CheckJail::system();
    let layout = jail.layout(Path::new("/r/.git"), Path::new("/q/worktree"), Some("/q/c"));
    let queue = env(&[
        ("CARGO_TARGET_DIR", "/home/boxd/q/cargo-target"),
        (BASE_ENV, "main"),
        (BATCH_ENV, "1"),
        ("PATH", "/home/boxd/.cargo/bin"),
        ("lower", "x"),
        (FRESH_ENV, "1"),
    ]);
    let pushed = env(&[("base", "abc123")]);
    let toolchains = ["1.100.1:rustfmt:".to_string()];
    let check = jail.check_env(&layout, &toolchains, &queue, &pushed);
    assert_eq!(
        value(&check, "CARGO_TARGET_DIR"),
        Some(layout.target.to_str().unwrap())
    );
    assert_eq!(value(&check, BASE_ENV), Some("abc123"), "the pushed commit");
    assert_eq!(value(&check, BATCH_ENV), Some("1"));
    assert_eq!(value(&check, "CARGO_NET_OFFLINE"), Some("true"));
    assert_eq!(value(&check, "AURA_QUEUE_OFFLINE"), Some("1"));
    assert_eq!(
        value(&check, "RUSTUP_TOOLCHAIN"),
        None,
        "the tree's file picks it"
    );
    assert_eq!(value(&check, FRESH_ENV), None);
    assert_eq!(value(&check, "lower"), None);
    assert!(
        check.iter().all(|(_, value)| !value.contains("/home/boxd")),
        "{check:?}"
    );
    let names: Vec<&str> = check.iter().map(|(name, _)| name.as_str()).collect();
    for name in ["PATH", "HOME", "CARGO_HOME", "RUSTUP_HOME"] {
        assert_eq!(names.iter().filter(|n| **n == name).count(), 1, "{name}");
    }
    let prepare = jail.prepare_env(&layout, ("abc", &toolchains), &queue);
    assert_eq!(value(&prepare, FRESH_ENV), Some("1"));
    assert_eq!(value(&prepare, "AURA_TOOLCHAINS"), Some("1.100.1:rustfmt:"));
    assert_eq!(
        value(&prepare, BATCH_ENV),
        None,
        "the queue's are the check's"
    );
}

#[test]
fn only_the_check_step_loses_the_network_and_only_work_is_writable() {
    let jail = CheckJail::system();
    let work = Path::new("/var/lib/aura-build/checks/x/work");
    let check = jail.properties(Step::Check, work, Duration::from_secs(60));
    let prepare = jail.properties(Step::Prepare, work, Duration::from_secs(60));
    for property in PROPERTIES {
        assert!(check.iter().any(|p| p == property), "{property}");
    }
    assert!(check.iter().any(|p| p == "PrivateNetwork=yes"));
    assert!(!prepare.iter().any(|p| p == "PrivateNetwork=yes"));
    assert!(check.iter().any(|p| p == "ProtectHome=yes"));
    assert!(check.iter().any(|p| p == "ProtectProc=invisible"));
    assert!(check
        .iter()
        .any(|p| p == "ReadWritePaths=/var/lib/aura-build/checks/x/work"));
    assert!(prepare
        .iter()
        .any(|p| p.starts_with("ReadWritePaths=") && p.ends_with("/var/lib/aura-build/rustup")));
    assert!(check
        .iter()
        .any(|p| p.starts_with("InaccessiblePaths=") && p.contains("/run/docker.sock")));
}

#[test]
fn a_units_command_reaches_its_shell_as_written() {
    use super::unit::systemd_literal;
    let script = r#"printf '%s\n' "${lock%.lock}" "$HOME" $$"#;
    assert_eq!(
        systemd_literal(script),
        r#"printf '%s\n' "$${lock%.lock}" "$$HOME" $$$$"#
    );
}

/// A repository with one commit, at `dir`.
fn repo(dir: &Path) -> String {
    let git = |args: &[&str]| {
        let out = std::process::Command::new("git")
            .args(["-c", "user.name=t", "-c", "user.email=t@t"])
            .args(args)
            .current_dir(dir)
            .output()
            .unwrap();
        assert!(out.status.success(), "{args:?}: {out:?}");
        String::from_utf8(out.stdout).unwrap().trim().to_string()
    };
    git(&["init", "-q", "-b", "main"]);
    std::fs::write(dir.join("hello.txt"), "hello\n").unwrap();
    git(&["add", "."]);
    git(&["commit", "-qm", "one"]);
    git(&["rev-parse", "HEAD"])
}

/// The jail's steps, unconfined: the check runs on the jail's own clone
/// of the node's commit, in the jail's folders, and its output reaches
/// the node's log.
#[tokio::test]
async fn an_unconfined_jail_checks_its_own_clone_of_the_commit() {
    let node = tempfile::tempdir().unwrap();
    let root = tempfile::tempdir().unwrap();
    let commit = repo(node.path());
    let jail = CheckJail::unconfined(root.path());
    let log = node.path().join("check.log");
    let command = "test \"$(git rev-parse HEAD)\" = \"$AURA_QUEUE_BASE\" && cat hello.txt \
                   && pwd && test \"$CARGO_NET_OFFLINE\" = true && test -z \"${SECRET:-}\"";
    let limits = CheckLimits::from(Duration::from_secs(60));
    let queue = env(&[(BASE_ENV, "HEAD"), ("CARGO_TARGET_DIR", "/nowhere/target")]);
    // A node variable that must not reach the check.
    let ran = run_check_in(Some(&jail), node.path(), (command, limits), &log, &queue).await;
    let said = std::fs::read_to_string(&log).unwrap();
    assert_eq!(ran, Ok(()), "{said}");
    assert!(said.contains("hello"), "{said}");
    assert!(said.contains(root.path().to_str().unwrap()), "{said}");
    let source = jail
        .layout(&node.path().join(".git"), node.path(), None)
        .source;
    assert!(source.join("HEAD").is_file(), "the source copy");
    let out = std::process::Command::new("git")
        .args([
            "rev-parse",
            &format!("refs/check/{}/head", hash(node.path())),
        ])
        .current_dir(&source)
        .output()
        .unwrap();
    assert_eq!(String::from_utf8(out.stdout).unwrap().trim(), commit);
}

#[tokio::test]
async fn a_jail_that_cannot_prepare_is_a_check_that_could_not_start() {
    let node = tempfile::tempdir().unwrap();
    let root = tempfile::tempdir().unwrap();
    let jail = CheckJail::unconfined(root.path());
    let log = node.path().join("check.log");
    let limits = CheckLimits::from(Duration::from_secs(60));
    // Not a git tree: nothing to push into the jail.
    let failure = run_check_in(Some(&jail), node.path(), ("true", limits), &log, &[])
        .await
        .unwrap_err();
    assert!(!failure.exited, "not the check's verdict");
    assert!(
        failure.reason.starts_with("could not start"),
        "{}",
        failure.reason
    );
}

#[tokio::test]
async fn a_failing_jailed_check_is_its_verdict() {
    let node = tempfile::tempdir().unwrap();
    let root = tempfile::tempdir().unwrap();
    repo(node.path());
    let jail = CheckJail::unconfined(root.path());
    let log = node.path().join("check.log");
    let limits = CheckLimits::from(Duration::from_secs(60));
    let failure = run_check_in(
        Some(&jail),
        node.path(),
        ("echo no; exit 3", limits),
        &log,
        &[],
    )
    .await
    .unwrap_err();
    assert!(failure.exited);
    assert!(failure.reason.contains("exit 3"), "{}", failure.reason);
}
