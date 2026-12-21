//! What a rerun of the failing tests on the plain target proves.
//!
//! The target is broken only when the rerun's own output shows one of
//! the tests that failed on the merge failing there too. Any other
//! failed rerun (cut off for time or silence, unable to start, failing
//! to build, failing other tests, or exiting non-zero for no reason
//! its output names) proves nothing about the target, and is said for
//! what it was. Before this, any non-zero exit read as the target
//! failing those tests on its own (r154 and r156, on a main whose
//! changelog was clean).

use crate::checks::CheckFailure;
use crate::failure::failed_tests;

/// Most failing tests an unproven rerun names.
const MOST_OTHERS: usize = 5;

/// What the rerun on the plain target showed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum OnTarget {
    /// It passed: the merge broke the tests
    Passed,
    /// Its output shows these tests, of those that failed on the merge,
    /// failing on the target too
    Confirmed(Vec<String>),
    /// It failed without showing any of them failing; why, in a few words
    Unproven(String),
}

/// Judge the rerun of `tests` on the target, which ended as `ran` and
/// printed `output`.
pub(super) fn judge(
    ran: &Result<(), CheckFailure>,
    output: &str,
    tests: &[String],
) -> OnTarget {
    let Err(failure) = ran else {
        return OnTarget::Passed;
    };
    let failed = failed_tests(output);
    let confirmed: Vec<String> = tests
        .iter()
        .filter(|test| failed.contains(test))
        .cloned()
        .collect();
    if !confirmed.is_empty() {
        return OnTarget::Confirmed(confirmed);
    }
    OnTarget::Unproven(unproven_why(failure, output, &failed))
}

/// Why a failed rerun that `failed` none of the tests asked about
/// proves nothing, from its `failure` and `output`.
fn unproven_why(failure: &CheckFailure, output: &str, failed: &[String]) -> String {
    let first_line = failure.reason.lines().next().unwrap_or_default();
    if failure.timed_out {
        // "check printed nothing for 10m; its processes were killed. ..."
        let cut = first_line.split(';').next().unwrap_or(first_line);
        return format!("it was cut off: {}", cut.trim());
    }
    if !failure.exited {
        return format!("it did not run: {}", first_line.trim());
    }
    if failed_to_build(output) {
        return "it failed to build".to_string();
    }
    if !failed.is_empty() {
        let mut named: Vec<&str> = failed
            .iter()
            .take(MOST_OTHERS)
            .map(String::as_str)
            .collect();
        if failed.len() > MOST_OTHERS {
            named.push("...");
        }
        return format!("it failed other tests: {}", named.join(", "));
    }
    let ended = first_line.trim().trim_end_matches(':');
    format!("it {ended} without a failing test in its output")
}

/// Whether `output` shows a compile error: rustc's `error[E...]` or
/// cargo's `could not compile`.
fn failed_to_build(output: &str) -> bool {
    output.lines().any(|line| {
        let line = line.trim_start();
        line.starts_with("error[E") || line.starts_with("error: could not compile")
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const TEST: &str = "changelog_fragments::no_duplicates";

    fn exited(code: i32) -> Result<(), CheckFailure> {
        Err(CheckFailure {
            command: "sh .aura/queue-check.sh".to_string(),
            reason: format!("ended with exit {code}:\n..."),
            timed_out: false,
            exited: true,
            code: Some(code),
        })
    }

    fn cut_off(why: &str) -> Result<(), CheckFailure> {
        Err(CheckFailure {
            command: "sh .aura/queue-check.sh".to_string(),
            reason: format!("{why}; its processes were killed. Its output ended:\n..."),
            timed_out: true,
            exited: false,
            code: None,
        })
    }

    fn judged(ran: &Result<(), CheckFailure>, output: &str) -> OnTarget {
        judge(ran, output, &[TEST.to_string()])
    }

    #[test]
    fn a_passing_rerun_is_the_merges_fault() {
        assert_eq!(judged(&Ok(()), ""), OnTarget::Passed);
    }

    #[test]
    fn the_same_test_failing_on_the_target_confirms_it_broken() {
        let libtest = format!("test {TEST} ... FAILED\n\nfailures:\n    {TEST}\n");
        let nextest = format!("        FAIL [   0.020s] (2/2) aura::it {TEST}\n");
        for output in [libtest, nextest] {
            assert_eq!(
                judged(&exited(101), &output),
                OnTarget::Confirmed(vec![TEST.to_string()]),
                "{output}"
            );
        }
    }

    #[test]
    fn a_confirmed_failure_counts_even_when_the_rerun_was_cut_off_after_it() {
        let output = format!("test {TEST} ... FAILED\n");
        let ran = cut_off("check printed nothing for 10m");
        assert_eq!(
            judged(&ran, &output),
            OnTarget::Confirmed(vec![TEST.to_string()])
        );
    }

    #[test]
    fn a_failed_rerun_without_the_test_failing_proves_nothing() {
        let other = "test other::case ... FAILED\n";
        let cases: [(Result<(), CheckFailure>, &str, &str); 6] = [
            (
                cut_off("check printed nothing for 10m"),
                "   Compiling aura v0.1.0\n",
                "it was cut off: check printed nothing for 10m",
            ),
            (
                cut_off("check timed out after 45m"),
                "",
                "it was cut off: check timed out after 45m",
            ),
            (
                Err(CheckFailure {
                    command: "sh x".to_string(),
                    reason: "could not start: no such file\n".to_string(),
                    timed_out: false,
                    exited: false,
                    code: None,
                }),
                "",
                "it did not run: could not start: no such file",
            ),
            (
                exited(101),
                "error[E0425]: cannot find value `x`\nerror: could not compile `aura`\n",
                "it failed to build",
            ),
            (exited(101), other, "it failed other tests: other::case"),
            (
                exited(1),
                "queue-check: fmt failed\n",
                "it ended with exit 1 without a failing test in its output",
            ),
        ];
        for (ran, output, why) in cases {
            assert_eq!(
                judged(&ran, output),
                OnTarget::Unproven(why.to_string()),
                "{output}"
            );
        }
    }

    #[test]
    fn many_other_failures_are_cut_short() {
        let output: String = (0..7)
            .map(|n| format!("test other::case_{n} ... FAILED\n"))
            .collect();
        let OnTarget::Unproven(why) = judged(&exited(101), &output) else {
            panic!("unproven");
        };
        assert!(why.ends_with("other::case_4, ..."), "{why}");
    }
}
