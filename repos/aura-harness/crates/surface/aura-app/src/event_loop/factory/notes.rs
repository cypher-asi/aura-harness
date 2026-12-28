//! What the merge queue tells the agents: the chat line for a queued
//! push and for an entry that ended, the prompt a failed entry's agent
//! acts on, the line for a queue that holds, and what a coordinator is
//! told of a broken target or a cause several branches share.

use aura_exec_merge_queue::{
    short_sha, Enqueued, FailureKind, Hold, HoldKind, MergeEntry, MergeStatus, Suspect,
};

/// Most characters of a failure's output the agent's prompt quotes.
const PROMPT_EXCERPT_CHARS: usize = 3_000;

/// The chat line for a push that was queued as `enqueued`; none for a
/// push seen again (a cloud turn's pushes are read twice).
pub(super) fn queued_note(branch: &str, target: &str, enqueued: &Enqueued) -> Option<String> {
    match enqueued {
        Enqueued::Added(id) => Some(format!("The hub queued {branch} for {target} ({id}).")),
        Enqueued::Updated(id) => Some(format!(
            "The hub updated its queue entry for {branch} with the new push ({id})."
        )),
        Enqueued::Duplicate(_) => None,
    }
}

/// The chat line for an entry that ended.
pub(super) fn outcome_line(entry: &MergeEntry) -> String {
    let detail = entry.detail.as_deref().unwrap_or_default();
    let pr = entry
        .pr
        .as_ref()
        .map_or(String::new(), |pr| format!(" {}", pr.url));
    match entry.status {
        MergeStatus::Merged => format!("Merge queue: {} merged{pr} ({detail}).", entry.branch),
        _ => format!("Merge queue: {} was not merged{pr}: {detail}", entry.branch),
    }
}

/// Add the last [`PROMPT_EXCERPT_CHARS`] of `output` to `prompt`, fenced;
/// nothing when it is blank.
fn push_output(prompt: &mut String, output: &str) {
    if output.trim().is_empty() {
        return;
    }
    let start = output.chars().count().saturating_sub(PROMPT_EXCERPT_CHARS);
    let output: String = output.chars().skip(start).collect();
    prompt.push_str(&format!("\nOutput:\n```text\n{output}\n```\n"));
}

/// What the agent whose merge into `target` failed is told to do: why,
/// in the first line of its detail, with the PR, the files or tests and
/// the output of the step that failed (the failure's excerpt, else the
/// rest of its detail: the end of a check's log), and to fix it on the
/// same branch.
pub(super) fn failure_prompt(entry: &MergeEntry, target: &str) -> String {
    let branch = &entry.branch;
    let pr = entry
        .pr
        .as_ref()
        .map_or(String::new(), |pr| format!(" through PR {}", pr.url));
    let detail = entry.detail.as_deref().unwrap_or("no reason given");
    let (why, rest) = detail.split_once('\n').unwrap_or((detail, ""));
    let mut prompt = format!(
        "The merge queue could not merge your push of `{branch}` ({}) into {target}{pr}: {why}\n",
        entry.short_head(),
    );
    let failure = entry.failure.as_ref();
    let kind = failure.map_or(FailureKind::Other, |failure| failure.kind);
    if let Some(failure) = failure {
        if !failure.files.is_empty() {
            prompt.push_str(&format!(
                "\nConflicting files: {}\n",
                failure.files.join(", ")
            ));
        }
        if !failure.tests.is_empty() {
            prompt.push_str(&format!("\nFailing tests: {}\n", failure.tests.join(", ")));
        }
    }
    push_output(
        &mut prompt,
        failure.and_then(|f| f.excerpt.as_deref()).unwrap_or(rest),
    );
    let fix = match kind {
        FailureKind::Conflict => "resolve the conflicts in those files and build it",
        FailureKind::Check => "make the build and the failing tests pass",
        FailureKind::Cancelled => "leave the branch as it is",
        FailureKind::Refused | FailureKind::Other => "fix what the reason says",
    };
    prompt.push_str(&format!(
        "\nFix it on this same branch, `{branch}`: pull {target} into your branch, {fix}, then \
         call git_ship again. It goes back into the merge queue, which tests it again{}. Don't \
         start a new branch or PR for this fix.",
        if entry.pr.is_some() {
            " on the same PR"
        } else {
            ""
        }
    ));
    prompt
}

/// The chat line for an agent whose entry waits because the queue holds.
pub(super) fn held_line(entry: &MergeEntry, hold: &Hold) -> String {
    let why = match hold.kind {
        HoldKind::ForgeUnavailable => "GitHub can't be reached or refused the queue's login",
        HoldKind::TargetBroken => "the target branch itself fails its checks",
        HoldKind::LeaseLost => "another merge queue of this repo is landing now",
        HoldKind::Runner => {
            "the queue's runner can't run the checks: its machine or tools are in trouble"
        }
        HoldKind::Systemic => {
            "entries of several branches failed the same way in a row, so the cause is shared \
             and one owner fixes it. Don't change your branch for it"
        }
        HoldKind::Unknown => "the queue is held for a reason this build doesn't know",
    };
    format!(
        "Merge queue: {} keeps its place and waits: {why}. Nothing is wrong with it; the queue \
         tries again on its own. ({})",
        entry.branch, hold.reason
    )
}

/// A commit that may have broken the target, and the agent whose queue
/// entry merged it; `None` for one merged outside the queue.
pub(super) struct Named<'a> {
    pub suspect: &'a Suspect,
    pub agent: Option<String>,
}

/// What the channel's coordinator and the suspects are told when the
/// target fails its own checks: which tests, their output, and the
/// commits since it last passed. `to_suspect` adds that their merge is
/// one of them and asks for the fix.
pub(super) fn broken_target_prompt(
    target: &str,
    hold: &Hold,
    named: &[Named<'_>],
    to_suspect: bool,
) -> String {
    let mut prompt = format!(
        "The merge queue found {target} broken: {}\n\nNo entry is blamed for it; the entries \
         that hit it wait until {target} moves.\n",
        hold.reason
    );
    if !hold.tests.is_empty() {
        prompt.push_str(&format!(
            "\nFailing on {target} itself: {}\n",
            hold.tests.join(", ")
        ));
    }
    push_output(&mut prompt, hold.excerpt.as_deref().unwrap_or_default());
    if !named.is_empty() {
        prompt.push_str(&format!(
            "\nCommits on {target} since it last passed, newest first:\n"
        ));
        for one in named {
            let who = one.agent.as_deref().map_or_else(
                || format!("merged outside the queue by {}", one.suspect.author),
                |agent| format!("merged through the queue for {agent}"),
            );
            prompt.push_str(&format!(
                "- {} {} ({who})\n",
                short_sha(&one.suspect.sha),
                one.suspect.subject
            ));
        }
    }
    prompt.push_str(if to_suspect {
        "\nYour merge is one of these. Check whether it broke them; if so, start a branch with \
         git_start_task, fix it, and ship it: the fix goes through the queue first."
    } else {
        "\nMake sure one member fixes it on a fresh branch and ships it; tell the others to wait."
    });
    prompt
}

/// What the channel's coordinator is told when the queue holds on a cause
/// entries of several branches share: the cause, who waits on it, and to
/// give it one owner.
pub(super) fn systemic_prompt(target: &str, hold: &Hold, waiting: &[MergeEntry]) -> String {
    let mut prompt = format!(
        "The merge queue into {target} holds on one shared cause: {}\n\nIt is no one branch's \
         fault. The entries that hit it wait in their places, uncharged, and the queue tries \
         again once {target} moves or at {} UTC.\n",
        hold.reason,
        hold.retry_at.format("%H:%M")
    );
    if !hold.tests.is_empty() {
        prompt.push_str(&format!("\nFailing tests: {}\n", hold.tests.join(", ")));
    }
    if let Some(excerpt) = &hold.excerpt {
        let start = excerpt.chars().count().saturating_sub(PROMPT_EXCERPT_CHARS);
        let excerpt: String = excerpt.chars().skip(start).collect();
        prompt.push_str(&format!("\nOutput:\n```text\n{excerpt}\n```\n"));
    }
    if !waiting.is_empty() {
        prompt.push_str("\nWaiting on it:\n");
        for entry in waiting {
            let who = entry.origin.agent_name.as_deref().unwrap_or("no agent");
            prompt.push_str(&format!("- {} {} ({who})\n", entry.id, entry.branch));
        }
    }
    prompt.push_str(
        "\nAssign one owner to the cause and have them fix it on a fresh branch (or outside the \
         repo, when it is GitHub's or the runner's); stop requeueing these entries, and don't ask \
         their members to fix their own branches or PRs.",
    );
    prompt
}

#[cfg(test)]
mod tests {
    use super::*;
    use aura_exec_merge_queue::{
        EntryId, Failure, MergeRequest, Origin, PrRef, QueueState, QueuedPush, RunOutcome,
    };

    fn failed_entry(failure: Failure) -> MergeEntry {
        let mut state = QueueState::default();
        let id = state
            .enqueue(
                MergeRequest {
                    push: QueuedPush {
                        branch: "aura/x-rus1".to_string(),
                        head: "0123456789".to_string(),
                        remote: Some("origin".to_string()),
                    },
                    origin: Origin::default(),
                },
                chrono::Utc::now(),
            )
            .id()
            .clone();
        state.claim_next(chrono::Utc::now());
        state
            .finish(&id, RunOutcome::Failed(failure), chrono::Utc::now())
            .unwrap_or_else(|| panic!("{id} finished"))
    }

    fn pr() -> PrRef {
        PrRef {
            node_id: None,
            number: 12,
            url: "https://github.com/o/r/pull/12".to_string(),
        }
    }

    #[test]
    fn a_failure_tells_the_agent_why_and_how_to_ship_again() {
        let entry = failed_entry("test `cargo test` ended with exit 101".into());
        let prompt = failure_prompt(&entry, "trunk");
        assert!(prompt.contains("aura/x-rus1"), "{prompt}");
        assert!(prompt.contains("exit 101"), "{prompt}");
        assert!(prompt.contains("git_ship"), "{prompt}");
        assert!(prompt.contains("pull trunk into your branch"), "{prompt}");
        assert!(!prompt.contains("main"), "{prompt}");
        assert!(outcome_line(&entry).contains("was not merged"));
    }

    #[test]
    fn a_conflict_names_the_pr_and_the_files_and_keeps_the_branch() {
        let entry = failed_entry(Failure {
            files: vec!["src/a.rs".to_string(), "src/b.rs".to_string()],
            pr: Some(pr()),
            ..Failure::new(FailureKind::Conflict, "conflicts with main at 1234")
        });
        let prompt = failure_prompt(&entry, "main");
        assert!(
            prompt.contains("https://github.com/o/r/pull/12"),
            "{prompt}"
        );
        assert!(
            prompt.contains("Conflicting files: src/a.rs, src/b.rs"),
            "{prompt}"
        );
        assert!(prompt.contains("same branch, `aura/x-rus1`"), "{prompt}");
        assert!(prompt.contains("same PR"), "{prompt}");
        assert!(outcome_line(&entry).contains("pull/12"));
    }

    #[test]
    fn a_failing_test_shows_its_name_and_output() {
        let entry = failed_entry(Failure {
            tests: vec!["cli_golden_top_level_help".to_string()],
            excerpt: Some("-  changelog\n+".to_string()),
            ..Failure::new(FailureKind::Check, "test `cargo test` ended with exit 101")
        });
        let prompt = failure_prompt(&entry, "main");
        assert!(
            prompt.contains("Failing tests: cli_golden_top_level_help"),
            "{prompt}"
        );
        assert!(prompt.contains("-  changelog"), "{prompt}");
        assert!(prompt.contains("failing tests pass"), "{prompt}");
    }

    #[test]
    fn a_failed_builds_output_is_quoted_once_in_a_fence() {
        let tail = "error: linking with `cc` failed: exit status: 1\nnote: final link failed";
        let reason = format!("build `bash .aura/queue-check.sh build` ended with exit 1:\n{tail}");
        let quoted = failed_entry(Failure {
            excerpt: Some(tail.to_string()),
            ..Failure::new(FailureKind::Check, reason.clone())
        });
        let unquoted = failed_entry(Failure::new(FailureKind::Check, reason));
        for entry in [quoted, unquoted] {
            let prompt = failure_prompt(&entry, "main");
            assert!(
                prompt.contains(&format!("Output:\n```text\n{tail}\n```")),
                "{prompt}"
            );
            assert_eq!(
                prompt.matches("linking with `cc` failed").count(),
                1,
                "{prompt}"
            );
            assert!(prompt.contains("into main: build `bash"), "{prompt}");
        }
    }

    #[test]
    fn a_broken_target_names_its_tests_and_who_merged_what() {
        let suspects = [
            Suspect {
                sha: "aaaaaaaa1111".to_string(),
                author: "n3o".to_string(),
                subject: "Merge branch 'main'".to_string(),
            },
            Suspect {
                sha: "bbbbbbbb2222".to_string(),
                author: "bot".to_string(),
                subject: "Merge pull request #84".to_string(),
            },
        ];
        let hold = Hold {
            reason: "main at aaaaaaaa fails cli_golden_top_level_help on its own".to_string(),
            kind: HoldKind::TargetBroken,
            since: chrono::Utc::now(),
            retry_at: chrono::Utc::now(),
            target_tip: Some("aaaaaaaa1111".to_string()),
            tests: vec!["cli_golden_top_level_help".to_string()],
            excerpt: Some("+  changelog".to_string()),
            suspects: suspects.to_vec(),
        };
        let named = [
            Named {
                suspect: &suspects[0],
                agent: None,
            },
            Named {
                suspect: &suspects[1],
                agent: Some("RUS204".to_string()),
            },
        ];
        let prompt = broken_target_prompt("main", &hold, &named, true);
        assert!(prompt.contains("No entry is blamed"), "{prompt}");
        assert!(
            prompt.contains("Failing on main itself: cli_golden_top_level_help"),
            "{prompt}"
        );
        assert!(
            prompt.contains("merged outside the queue by n3o"),
            "{prompt}"
        );
        assert!(prompt.contains("through the queue for RUS204"), "{prompt}");
        assert!(prompt.contains("git_start_task"), "{prompt}");
        assert!(!broken_target_prompt("main", &hold, &named, false).contains("Your merge"));
    }

    #[test]
    fn a_runner_hold_tells_the_agent_its_entry_waits_through_no_fault_of_its_own() {
        let entry = failed_entry("x".into());
        let hold = Hold {
            reason: "the runner can't run build `sh ci/check` (exit 127)".to_string(),
            kind: HoldKind::Runner,
            since: chrono::Utc::now(),
            retry_at: chrono::Utc::now(),
            target_tip: None,
            tests: Vec::new(),
            excerpt: None,
            suspects: Vec::new(),
        };
        let line = held_line(&entry, &hold);
        assert!(line.contains("runner can't run the checks"), "{line}");
        assert!(line.contains("Nothing is wrong with it"), "{line}");
        assert!(line.contains("exit 127"), "{line}");
    }

    #[test]
    fn a_systemic_hold_tells_members_to_leave_their_branch_and_the_coordinator_to_name_one_owner() {
        let entry = failed_entry("x".into());
        let hold = Hold {
            reason: "entries of 3 branches in a row (a, b, c) ended the same way in the land \
                     step, nothing landing between them: GitHub check cargo machete failed"
                .to_string(),
            kind: HoldKind::Systemic,
            since: chrono::Utc::now(),
            retry_at: chrono::Utc::now(),
            target_tip: None,
            tests: Vec::new(),
            excerpt: None,
            suspects: Vec::new(),
        };
        let line = held_line(&entry, &hold);
        assert!(line.contains("Don't change your branch"), "{line}");
        assert!(line.contains("cargo machete"), "{line}");
        let prompt = systemic_prompt("main", &hold, std::slice::from_ref(&entry));
        assert!(prompt.contains("cargo machete"), "{prompt}");
        assert!(prompt.contains("Assign one owner"), "{prompt}");
        assert!(prompt.contains("stop requeueing"), "{prompt}");
        assert!(
            prompt.contains(&format!("- {} aura/x-rus1", entry.id)),
            "{prompt}"
        );
    }

    #[test]
    fn the_queued_note_says_where_the_push_is() {
        let id = EntryId::from_seq(4);
        let note = |enqueued| queued_note("aura/x", "main", &enqueued).unwrap_or_default();
        let added = note(Enqueued::Added(id.clone()));
        assert!(added.contains("hub queued") && added.contains("q4"));
        assert!(note(Enqueued::Updated(id.clone())).contains("new push"));
        assert_eq!(
            queued_note("aura/x", "main", &Enqueued::Duplicate(id)),
            None
        );
    }
}
