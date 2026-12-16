//! The jail on a real machine: `sudo` without a password and systemd,
//! as on a boxd machine. Ignored elsewhere; run on a machine that is not
//! a live runner:
//!
//! ```sh
//! cargo test -p aura-exec-merge-queue --lib -- --ignored the_systemd_check_jail
//! ```
//!
//! `the_systemd_check_jail_runs_a_check` runs `AURA_JAIL_CHECK` (default
//! `bash .aura/queue-check.sh build`) on the commit checked out in
//! `AURA_JAIL_CHECK_DIR` (default: this checkout's top), as the queue
//! would, so this repository's real checks can be tried in the jail.
//! Delete the `aura-build` user and `/var/lib/aura-build` afterwards on
//! a machine that isn't a runner or build provider.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use super::*;
use crate::checks::{run_check_in, CheckLimits};

/// A repository at `dir` with a toolchain file and one commit.
fn hostile_repo(dir: &Path) {
    let git = |args: &[&str]| {
        let out = std::process::Command::new("git")
            .args(["-c", "user.name=t", "-c", "user.email=t@t"])
            .args(args)
            .current_dir(dir)
            .output()
            .unwrap();
        assert!(out.status.success(), "{args:?}: {out:?}");
    };
    git(&["init", "-q", "-b", "main"]);
    std::fs::write(
        dir.join("rust-toolchain.toml"),
        "[toolchain]\nchannel = \"1.100.1\"\ncomponents = [\"rustfmt\", \"clippy\"]\nprofile = \"minimal\"\n",
    )
    .unwrap();
    git(&["add", "."]);
    git(&["commit", "-qm", "one"]);
}

/// A check that tries what a hostile test would, and exits 0 only when
/// each attempt failed; `secret` is a file in the node's home.
fn escape_attempts(secret: &Path, node_pid: u32) -> String {
    let secret = secret.display();
    format!(
        "set -u; fail=0; \
         t() {{ if sh -c \"$1\" >/dev/null 2>&1; then echo \"ESCAPED: $1\"; fail=1; else echo \"held: $1\"; fi; }}; \
         [ \"$(id -un)\" = aura-build ] || {{ echo \"ran as $(id -un)\"; fail=1; }}; \
         t 'cat {secret}'; \
         t 'ls /home/*/.config'; \
         t 'cat /proc/{node_pid}/environ'; \
         t 'sudo -n true'; \
         t 'touch /usr/local/bin/x'; \
         t 'getent hosts github.com'; \
         t 'curl -sS --max-time 5 https://github.com'; \
         t 'bash -c \"exec 3<>/dev/tcp/140.82.121.4/443\"'; \
         t 'curl -sf --max-time 5 --unix-socket /var/run/docker.sock http://localhost/version'; \
         env | grep -q bxds_ && {{ echo 'ESCAPED: a placeholder in the environment'; fail=1; }}; \
         cargo --version && rustfmt --version || fail=1; \
         exit $fail"
    )
}

#[tokio::test]
#[ignore = "needs passwordless sudo and systemd: a boxd machine that isn't a runner"]
async fn the_systemd_check_jail_holds_a_hostile_check() {
    let home = PathBuf::from(std::env::var_os("HOME").unwrap());
    let node = tempfile::tempdir_in(&home).unwrap();
    hostile_repo(node.path());
    let secret = node.path().join("git-credentials");
    std::fs::write(&secret, "https://x-access-token:bxds_test@github.com\n").unwrap();
    let jail = CheckJail::system();
    let log = node.path().join("check.log");
    let command = escape_attempts(&secret, std::process::id());
    let limits = CheckLimits::from(Duration::from_secs(20 * 60));
    let ran = run_check_in(Some(&jail), node.path(), (&command, limits), &log, &[]).await;
    let said = std::fs::read_to_string(&log).unwrap();
    println!("{said}");
    assert_eq!(ran, Ok(()), "{said}");
    assert!(!said.contains("ESCAPED"), "{said}");
}

#[tokio::test]
#[ignore = "needs passwordless sudo and systemd: a boxd machine that isn't a runner"]
async fn the_systemd_check_jail_stops_a_check_cut_off() {
    let home = PathBuf::from(std::env::var_os("HOME").unwrap());
    let node = tempfile::tempdir_in(&home).unwrap();
    hostile_repo(node.path());
    let jail = CheckJail::system();
    let log = node.path().join("check.log");
    let limits = CheckLimits {
        total: Duration::from_secs(10),
        silence: Duration::from_secs(600),
    };
    let command = "echo started; sleep 600";
    let failure = run_check_in(Some(&jail), node.path(), (command, limits), &log, &[])
        .await
        .unwrap_err();
    assert!(failure.timed_out, "{}", failure.reason);
    // The unit's stop runs on a thread; give it a moment.
    for _ in 0..60 {
        let units = std::process::Command::new("systemctl")
            .args(["list-units", "--no-legend", "aura-check-run-*"])
            .output()
            .unwrap();
        if String::from_utf8_lossy(&units.stdout).trim().is_empty() {
            return;
        }
        std::thread::sleep(Duration::from_millis(500));
    }
    panic!("the cut-off check's unit still runs");
}

#[tokio::test]
#[ignore = "needs passwordless sudo and systemd, and builds this repository: minutes to hours"]
async fn the_systemd_check_jail_runs_a_check() {
    let dir = std::env::var_os("AURA_JAIL_CHECK_DIR").map_or_else(
        || PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../../../.."),
        PathBuf::from,
    );
    let dir = std::fs::canonicalize(dir).unwrap();
    let command = std::env::var("AURA_JAIL_CHECK")
        .unwrap_or_else(|_| "bash .aura/queue-check.sh build".to_string());
    let base = std::env::var("AURA_QUEUE_BASE").unwrap_or_else(|_| "HEAD^1".to_string());
    let jail = CheckJail::system();
    let log = std::env::temp_dir().join("aura-jail-check.log");
    let limits = CheckLimits {
        total: Duration::from_secs(4 * 60 * 60),
        silence: Duration::from_secs(20 * 60),
    };
    let mut env = vec![
        (crate::checks::BASE_ENV.to_string(), base),
        (
            "CARGO_TARGET_DIR".to_string(),
            "/jail-test/cargo-target".to_string(),
        ),
    ];
    // The script's switches, as a queue would set them.
    env.extend(
        std::env::vars()
            .filter(|(name, _)| name.starts_with("AURA_QUEUE_") && name != crate::checks::BASE_ENV),
    );
    let ran = run_check_in(Some(&jail), &dir, (&command, limits), &log, &env).await;
    let said = std::fs::read_to_string(&log).unwrap_or_default();
    assert_eq!(ran, Ok(()), "{}", crate::checks::tail(&said));
}
