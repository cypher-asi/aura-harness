//! A repo's merge queue as the QUEUE tab shows it.

use aura_exec_merge_queue::{short_sha, MergeEntry, MergeStatus};
use aura_ui::events::{MergeEntryView, MergeQueueView, MergeStateView};

/// The view of `entries` (oldest first) of the queue of the repo at
/// `repo`, merging into `target`, with `older` finished merges not in
/// them and the repo's page on GitHub, `web`: the entry that changed
/// last first, as `queue_status` lists them ([`MergeEntry::changed_at`]),
/// each open entry with the work it overlaps
/// ([`super::overlap::entry_overlaps`]).
pub(crate) fn queue_view(
    target: &str,
    repo: &str,
    entries: &[MergeEntry],
    older: u64,
    web: Option<String>,
) -> MergeQueueView {
    let mut overlaps = super::overlap::entry_overlaps(entries, repo);
    let mut newest: Vec<&MergeEntry> = entries.iter().rev().collect();
    // Stable: entries that changed at the same time keep the newest
    // place in the queue first.
    newest.sort_by_key(|entry| std::cmp::Reverse(entry.changed_at()));
    let entries = newest
        .into_iter()
        .map(|entry| {
            let mut view = entry_view(entry);
            view.overlaps = overlaps.remove(&entry.id).unwrap_or_default();
            view
        })
        .collect();
    MergeQueueView {
        target: target.to_string(),
        repo: repo.to_string(),
        entries,
        older,
        web,
        broken: None,
        paused: None,
        cleared: None,
        runner: None,
        live: Vec::new(),
        runner_heard: None,
    }
}

/// Where `entry` is or was tested: the machine of the runner that tested
/// it (kept once that run finished), else this computer once it ran here.
pub(crate) fn tested_on(entry: &MergeEntry) -> Option<String> {
    match entry.tested_by.as_deref() {
        Some(by) => Some(by.strip_prefix("runner:").unwrap_or(by).to_string()),
        None => entry.started_at.map(|_| THIS_COMPUTER.to_string()),
    }
}

/// Where a merge the hub tests itself is tested.
pub(crate) const THIS_COMPUTER: &str = "this computer";

fn entry_view(entry: &MergeEntry) -> MergeEntryView {
    MergeEntryView {
        id: entry.id.to_string(),
        branch: entry.branch.clone(),
        head: entry.short_head().to_string(),
        agent: entry.origin.agent_name.clone(),
        state: state_view(entry),
        queued_at: entry.enqueued_at.to_rfc3339(),
        started_at: entry.started_at.map(|at| at.to_rfc3339()),
        finished_at: entry.finished_at.map(|at| at.to_rfc3339()),
        changed_at: Some(entry.changed_at().to_rfc3339()),
        attempts: entry.attempts,
        detail: entry.detail.clone(),
        merged: entry
            .merged
            .as_deref()
            .map(|sha| short_sha(sha).to_string()),
        overlaps: Vec::new(),
        failing_tests: entry
            .failure
            .as_ref()
            .map(|failure| failure.tests.clone())
            .unwrap_or_default(),
        failure_excerpt: entry.failure.as_ref().and_then(failure_excerpt),
        pr: entry.pr.as_ref().map(|pr| pr.url.clone()),
        parked: entry.parked_at.is_some(),
        found_on_github: entry.origin.found_on_github,
        waiting: None,
        tested_on: tested_on(entry),
        channel: entry.origin.channel.clone(),
    }
}

/// What a failure's QUEUE block shows under its tests: their output, or
/// the files that conflicted.
fn failure_excerpt(failure: &aura_exec_merge_queue::Failure) -> Option<String> {
    failure.excerpt.clone().or_else(|| {
        (!failure.files.is_empty()).then(|| format!("Conflicts in {}", failure.files.join(", ")))
    })
}

/// `entry`'s state as the QUEUE tab shows it: a failure a later merge of
/// its branch superseded shows as such, not as a failure to fix.
fn state_view(entry: &MergeEntry) -> MergeStateView {
    if entry.status == MergeStatus::Failed && !entry.is_open_failure() {
        return MergeStateView::Superseded;
    }
    match entry.status {
        MergeStatus::Queued => MergeStateView::Queued,
        MergeStatus::Running => MergeStateView::Running,
        MergeStatus::Merged => MergeStateView::Merged,
        MergeStatus::Failed => MergeStateView::Failed,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use aura_exec_merge_queue::{MergeRequest, Origin, QueueState, QueuedPush};

    #[test]
    fn the_view_lists_the_newest_merge_first_with_its_details() {
        let mut state = QueueState::default();
        for branch in ["aura/old", "aura/new"] {
            state.enqueue(
                MergeRequest {
                    push: QueuedPush {
                        branch: branch.to_string(),
                        head: "0123456789abcdef".to_string(),
                        remote: Some("origin".to_string()),
                    },
                    origin: Origin {
                        agent_name: Some("RUS1".to_string()),
                        ..Origin::default()
                    },
                },
                chrono::Utc::now(),
            );
        }
        let view = queue_view("main", "/repo", &state.entries, 7, None);
        assert_eq!(view.older, 7);
        assert_eq!(view.target, "main");
        assert_eq!(view.entries[0].branch, "aura/new");
        assert_eq!(view.entries[1].branch, "aura/old");
        assert_eq!(view.entries[0].head, "01234567");
        assert_eq!(view.entries[0].agent.as_deref(), Some("RUS1"));
        assert_eq!(view.entries[0].state, MergeStateView::Queued);
        assert_eq!(view.web, None);
        let linked = queue_view(
            "main",
            "/repo",
            &state.entries,
            7,
            Some("https://github.com/o/r".into()),
        );
        assert_eq!(linked.web.as_deref(), Some("https://github.com/o/r"));
        assert_eq!(
            linked.branch_url(&linked.entries[0].branch).as_deref(),
            Some("https://github.com/o/r/tree/aura/new")
        );
    }

    #[test]
    fn open_entries_that_change_the_same_files_show_each_other() {
        let mut state = QueueState::default();
        for (branch, agent) in [("aura/a", "RUS1"), ("aura/b", "RUS2")] {
            let head = format!("{branch}-head");
            let id = state
                .enqueue(
                    MergeRequest {
                        push: QueuedPush {
                            branch: branch.to_string(),
                            head: head.clone(),
                            remote: None,
                        },
                        origin: Origin {
                            agent_name: Some(agent.to_string()),
                            ..Origin::default()
                        },
                    },
                    chrono::Utc::now(),
                )
                .id()
                .clone();
            state.record_files(&id, &head, vec!["src/shared.rs".to_string()]);
        }
        let view = queue_view("main", "/repo", &state.entries, 0, None);
        assert_eq!(
            view.entries[0].overlaps,
            ["q1 aura/a (RUS1): src/shared.rs"]
        );
        assert_eq!(
            view.entries[1].overlaps,
            ["q2 aura/b (RUS2): src/shared.rs"]
        );
    }

    #[test]
    fn a_running_entry_says_when_it_started_and_an_old_view_still_reads() {
        let mut state = QueueState::default();
        state.enqueue(
            MergeRequest {
                push: QueuedPush {
                    branch: "aura/run".to_string(),
                    head: "0123456789abcdef".to_string(),
                    remote: None,
                },
                origin: Origin::default(),
            },
            chrono::Utc::now(),
        );
        let view = queue_view("main", "/repo", &state.entries, 0, None);
        assert_eq!(view.entries[0].started_at, None, "not run yet");
        let started = chrono::Utc::now();
        let claimed = state.claim_next(started).unwrap();
        assert_eq!(claimed.started_at, Some(started));
        let view = queue_view("main", "/repo", &state.entries, 0, None);
        assert_eq!(view.entries[0].state, MergeStateView::Running);
        assert_eq!(
            view.entries[0].started_at.as_deref(),
            Some(started.to_rfc3339().as_str())
        );

        // A view sent before `started_at` was.
        let old = r#"{"id":"q1","branch":"aura/x","head":"abc","state":"running",
            "queued_at":"2024-11-27T20:31:00Z"}"#;
        let entry: MergeEntryView = serde_json::from_str(old).unwrap();
        assert_eq!(entry.started_at, None);
        assert_eq!(entry.state, MergeStateView::Running);
    }

    #[test]
    fn a_failure_a_later_merge_superseded_shows_as_superseded() {
        let mut state = QueueState::default();
        let push = |state: &mut QueueState, head: &str| {
            state.enqueue(
                MergeRequest {
                    push: QueuedPush {
                        branch: "aura/x-rus1".to_string(),
                        head: head.to_string(),
                        remote: Some("origin".to_string()),
                    },
                    origin: Origin::default(),
                },
                chrono::Utc::now(),
            );
            let claimed = state.claim_next(chrono::Utc::now()).unwrap();
            claimed.id
        };
        let first = push(&mut state, "h1");
        state.finish(
            &first,
            aura_exec_merge_queue::RunOutcome::Failed("conflicts with main".into()),
            chrono::Utc::now(),
        );
        let view = queue_view("main", "/repo", &state.entries, 0, None);
        assert_eq!(
            view.entries[0].state,
            MergeStateView::Failed,
            "open until fixed"
        );
        let second = push(&mut state, "h2");
        state.finish(
            &second,
            aura_exec_merge_queue::RunOutcome::Merged {
                merged: "m".to_string(),
                note: String::new(),
                pr: None,
            },
            chrono::Utc::now(),
        );
        let view = queue_view("main", "/repo", &state.entries, 0, None);
        assert_eq!(view.entries[0].state, MergeStateView::Merged);
        assert_eq!(view.entries[1].state, MergeStateView::Superseded);
    }

    #[test]
    fn an_older_entry_the_runner_tests_or_lands_is_listed_first() {
        let at = |s: i64| chrono::DateTime::from_timestamp(1_700_000_000 + s, 0).unwrap();
        let mut state = QueueState::default();
        for (branch, queued) in [("aura/old", at(0)), ("aura/new", at(10))] {
            let push = QueuedPush {
                branch: branch.to_string(),
                head: format!("{branch}-head"),
                remote: Some("origin".to_string()),
            };
            let origin = Origin::default();
            state.enqueue(MergeRequest { push, origin }, queued);
        }
        let first = state.claim_next(at(20)).unwrap().id;
        let order = |state: &QueueState| -> Vec<(String, MergeStateView)> {
            let view = queue_view("main", "/repo", &state.entries, 0, None);
            (view.entries.iter())
                .map(|entry| (entry.branch.clone(), entry.state))
                .collect()
        };
        assert_eq!(
            order(&state),
            [
                ("aura/old".to_string(), MergeStateView::Running),
                ("aura/new".to_string(), MergeStateView::Queued),
            ],
            "the entry under test first, as queue_status lists it"
        );
        let landed = aura_exec_merge_queue::RunOutcome::Merged {
            merged: "m".to_string(),
            note: String::new(),
            pr: None,
        };
        state.finish(&first, landed, at(30));
        let view = queue_view("main", "/repo", &state.entries, 0, None);
        assert_eq!(view.entries[0].branch, "aura/old", "its landing first");
        assert_eq!(
            view.entries[0].changed_at.as_deref(),
            Some(at(30).to_rfc3339().as_str())
        );
    }

    #[test]
    fn a_landing_of_the_runner_names_its_machine_and_one_here_this_computer() {
        let now = chrono::Utc::now();
        let landed = || aura_exec_merge_queue::RunOutcome::Merged {
            merged: "m".to_string(),
            note: String::new(),
            pr: None,
        };
        let request = |branch: &str| MergeRequest {
            push: QueuedPush {
                branch: branch.to_string(),
                head: format!("{branch}-head"),
                remote: Some("origin".to_string()),
            },
            origin: Origin::default(),
        };
        let mut runner = QueueState::default();
        runner.enqueue(request("aura/there"), now);
        let run = runner.claim_next(now).unwrap();
        runner.finish(&run.id, landed(), now);

        let mut hub = QueueState::default();
        hub.mirror(runner.entries.clone(), "runner:aura-queue-8ca31cee", now);
        hub.enqueue(request("aura/here"), now);
        let run = hub.claim_next(now).unwrap();
        hub.finish(&run.id, landed(), now);

        let on = |branch: &str| {
            let entry = hub.entries.iter().find(|e| e.branch == branch).unwrap();
            tested_on(entry)
        };
        assert_eq!(on("aura/there").as_deref(), Some("aura-queue-8ca31cee"));
        assert_eq!(on("aura/here").as_deref(), Some(THIS_COMPUTER));
    }
}
