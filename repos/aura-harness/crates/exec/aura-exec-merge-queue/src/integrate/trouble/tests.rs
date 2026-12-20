#![allow(clippy::unwrap_used, clippy::expect_used)]

use super::*;
use crate::error::QueueError;
use crate::integrate::Stop;

fn exited(reason: &str) -> CheckFailure {
    CheckFailure {
        command: "sh ci/check".to_string(),
        reason: reason.to_string(),
        timed_out: false,
        exited: true,
        code: Some(1),
    }
}

#[test]
fn git_errors_read_as_the_forge_the_runner_or_nobody() {
    use Trouble::{Forge, Runner};
    let cases: &[(&str, &str, Option<Trouble>)] = &[
        (
            "fetch",
            "fatal: unable to access 'https://github.com/o/r/': Could not resolve host: github.com",
            Some(Forge),
        ),
        (
            "push",
            "error: RPC failed; HTTP 502 curl 22 The requested URL returned error: 502",
            Some(Forge),
        ),
        (
            "fetch",
            "fatal: the remote end hung up unexpectedly",
            Some(Forge),
        ),
        ("fetch", "timed out after 120s", Some(Forge)),
        ("ls-remote", "timed out after 120s", Some(Forge)),
        ("merge", "timed out after 120s", Some(Runner)),
        (
            "worktree",
            "could not start git: No such file or directory",
            Some(Runner),
        ),
        (
            "checkout",
            "error: unable to write file a.txt: No space left on device",
            Some(Runner),
        ),
        (
            "merge",
            "fatal: Unable to create '/w/.git/index.lock': File exists.",
            Some(Runner),
        ),
        ("merge", "CONFLICT (content): Merge conflict in a.txt", None),
        (
            "fetch",
            "fatal: couldn't find remote ref refs/heads/aura/x",
            None,
        ),
        ("rev-parse", "fatal: bad revision 'abc'", None),
    ];
    for (command, said, trouble) in cases {
        assert_eq!(git_trouble(command, said), *trouble, "{command}: {said}");
    }
}

#[test]
fn a_check_fails_the_way_a_runner_does_only_for_listed_symptoms() {
    let not_started = CheckFailure {
        exited: false,
        ..exited("could not start: No such file or directory")
    };
    let timed_out = CheckFailure {
        timed_out: true,
        exited: false,
        ..exited("check timed out after 30m")
    };
    let cases: Vec<(CheckFailure, bool)> = vec![
        (not_started, true),
        (
            exited("ended with exit 127:\nsh: 1: scripts/queue-check.sh: not found"),
            true,
        ),
        (
            exited("ended with exit 1:\nrust-lld: error: undefined hidden symbol: foo"),
            true,
        ),
        (
            exited("ended with exit 101:\nerror: linker `cc` not found"),
            true,
        ),
        (
            exited("ended with exit 101:\nerror: package `x` cannot be built because it requires rustc 1.91"),
            true,
        ),
        (
            exited("ended with exit 101:\nerror: failed to load manifest for workspace member `b3probe`"),
            true,
        ),
        (
            exited("ended with exit 101:\nwrite: No space left on device"),
            true,
        ),
        (
            exited("ended with exit 101:\ntest a ... FAILED\nassertion failed"),
            false,
        ),
        (timed_out, false),
    ];
    for (failure, symptom) in cases {
        assert_eq!(
            check_symptom(&failure).is_some(),
            symptom,
            "{}",
            failure.reason
        );
    }
}

#[test]
fn a_missing_branch_the_remote_still_lists_holds_and_a_gone_one_fails() {
    let said = "fatal: couldn't find remote ref refs/heads/aura/x";
    let listed = "abc123\trefs/heads/aura/x";
    match missing_branch("aura/x", "origin", listed, said) {
        Stop::Hold(hold) => {
            assert_eq!(hold.kind, HoldKind::Runner);
            assert!(hold.reason.contains("still lists"), "{}", hold.reason);
        }
        _ => panic!("a listed branch is the runner's fetch failing"),
    }
    match missing_branch("aura/x", "origin", "", said) {
        Stop::Fail(failure) => {
            assert!(
                failure.reason.contains("aura/x is gone from origin"),
                "{}",
                failure.reason
            );
        }
        _ => panic!("a branch the remote lacks is gone"),
    }
}

#[test]
fn a_missing_ref_is_told_by_its_full_name() {
    let said = "fatal: couldn't find remote ref refs/heads/main";
    assert!(lacks_ref(said, "refs/heads/main"));
    assert!(!lacks_ref(said, "refs/heads/aura/main-fix"));
    assert!(!lacks_ref("fatal: early EOF", "refs/heads/main"));
}

#[test]
fn queue_errors_hold_for_trouble_and_fail_for_the_rest() {
    let git = |command: &str, reason: &str| QueueError::Git {
        command: command.to_string(),
        reason: reason.to_string(),
    };
    let held = |error: QueueError| match Stop::from(error) {
        Stop::Hold(hold) => Some(hold.kind),
        _ => None,
    };
    assert_eq!(
        held(git(
            "fetch",
            "fatal: unable to access: Connection reset by peer"
        )),
        Some(HoldKind::ForgeUnavailable)
    );
    assert_eq!(
        held(git("checkout", "fatal: No space left on device")),
        Some(HoldKind::Runner)
    );
    let io = QueueError::Io {
        path: "/w/merge".to_string(),
        source: std::io::Error::other("disk gone"),
    };
    assert_eq!(held(io), Some(HoldKind::Runner));
    let unverified = QueueError::UnverifiedDestination("gh api: HTTP 401".to_string());
    assert_eq!(held(unverified), Some(HoldKind::Runner));
    assert!(matches!(
        Stop::from(git("rev-parse", "fatal: bad revision 'abc'")),
        Stop::Fail(failure) if failure.kind == FailureKind::Other
    ));
}

#[test]
fn a_runner_hold_quotes_the_end_of_long_output() {
    let long = format!("{}END", "x".repeat(5_000));
    let hold = runner_hold("r".to_string(), Some("t1".to_string()), Some(long));
    let excerpt = hold.excerpt.unwrap();
    assert!(excerpt.ends_with("END") && excerpt.chars().count() == EXCERPT_CHARS);
    assert_eq!(hold.target_tip.as_deref(), Some("t1"));
    assert!(hold.retry_at > hold.since);
}
