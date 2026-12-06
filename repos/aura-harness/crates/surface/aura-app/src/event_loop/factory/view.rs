//! A repo's merge queue as the QUEUE tab shows it.

use aura_exec_merge_queue::tree::{PlaceAt, TreePlace};
use aura_exec_merge_queue::{short_sha, MergeEntry, MergeStatus};
use aura_ui::events::{MergeEntryView, MergeQueueView, MergeStateView, TreeAtView, TreePlaceView};

/// The view of `entries` (oldest first) of the queue of the repo at
/// `repo`, merging into `target`, with `older` finished merges not in
/// them and the repo's page on GitHub, `web`: newest queued first
/// ([`newest_queued_first`]), each open entry with the work it overlaps
/// ([`super::overlap::entry_overlaps`]).
pub(crate) fn queue_view(
    target: &str,
    repo: &str,
    entries: &[MergeEntry],
    older: u64,
    web: Option<String>,
) -> MergeQueueView {
    let mut overlaps = super::overlap::entry_overlaps(entries, repo);
    let mut newest: Vec<&MergeEntry> = entries.iter().collect();
    newest.sort_by(|a, b| newest_queued_first(a, b));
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
        leaves: 0,
    }
}

/// QUEUE's order: newest queued first, the higher id first on a tie, so
/// the newest entry is always on top and nothing moves when an entry is
/// claimed, put back by a batch that split, started, retried or landed:
/// only a new entry comes in, on top. The coordinator's `queue_status`
/// lists by last change instead ([`MergeEntry::changed_at`]).
pub(crate) fn newest_queued_first(a: &MergeEntry, b: &MergeEntry) -> std::cmp::Ordering {
    b.enqueued_at
        .cmp(&a.enqueued_at)
        .then_with(|| b.id.seq().cmp(&a.id.seq()))
        .then_with(|| b.id.cmp(&a.id))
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
        place: place_view(entry),
    }
}

/// Where the queue's tree of checks has `entry`, while it waits or runs:
/// a finished entry has no place, and neither has one a newer queue put
/// somewhere this build does not know.
fn place_view(entry: &MergeEntry) -> Option<TreePlaceView> {
    if !matches!(entry.status, MergeStatus::Queued | MergeStatus::Running) {
        return None;
    }
    let TreePlace { leaf, at } = entry.place?;
    let at = match at {
        PlaceAt::Waiting => TreeAtView::Waiting,
        PlaceAt::Checking => TreeAtView::Checking,
        PlaceAt::Narrowing => TreeAtView::Narrowing,
        PlaceAt::Passed => TreeAtView::Passed,
        PlaceAt::Root => TreeAtView::Root,
        PlaceAt::Alone => TreeAtView::Alone,
        PlaceAt::Unknown => return None,
    };
    Some(TreePlaceView { leaf, at })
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
    fn an_open_entry_shows_its_place_in_the_tree_a_finished_one_none() {
        let mut state = QueueState::default();
        for branch in ["aura/a", "aura/b", "aura/c"] {
            let push = QueuedPush {
                branch: branch.to_string(),
                head: format!("{branch}-head"),
                remote: None,
            };
            let origin = Origin::default();
            state.enqueue(MergeRequest { push, origin }, chrono::Utc::now());
        }
        state.entries[0].place = Some(TreePlace::on(1, PlaceAt::Passed));
        state.entries[1].place = Some(TreePlace::off(PlaceAt::Unknown));
        state.entries[2].place = Some(TreePlace::on(0, PlaceAt::Root));
        state.entries[2].status = MergeStatus::Merged;
        let view = queue_view("main", "/repo", &state.entries, 0, None);
        let places: Vec<(&str, Option<TreePlaceView>)> = view
            .entries
            .iter()
            .map(|entry| (entry.id.as_str(), entry.place))
            .collect();
        let passed = TreePlaceView {
            leaf: Some(1),
            at: TreeAtView::Passed,
        };
        assert_eq!(
            places,
            [("q3", None), ("q2", None), ("q1", Some(passed))],
            "a finished entry and a place this build does not know show none"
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
    fn an_older_entry_the_runner_tests_or_lands_keeps_its_place_and_says_when() {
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
                ("aura/new".to_string(), MergeStateView::Queued),
                ("aura/old".to_string(), MergeStateView::Running),
            ],
            "by when each was queued, the entry under test where it was"
        );
        let landed = aura_exec_merge_queue::RunOutcome::Merged {
            merged: "m".to_string(),
            note: String::new(),
            pr: None,
        };
        state.finish(&first, landed, at(30));
        let view = queue_view("main", "/repo", &state.entries, 0, None);
        assert_eq!(view.entries[1].branch, "aura/old", "its landing in place");
        assert_eq!(
            view.entries[1].changed_at.as_deref(),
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

    /// The ids of `state`'s entries as the view lists them.
    fn listed(state: &QueueState) -> Vec<String> {
        let view = queue_view("main", "/repo", &state.entries, 0, None);
        view.entries.into_iter().map(|entry| entry.id).collect()
    }

    #[test]
    fn the_order_is_newest_queued_first_and_stays_through_a_split_batch() {
        use aura_exec_merge_queue::{Failure, FailureKind, RunOutcome};
        let start = chrono::Utc::now();
        let at = |minutes: i64| start + chrono::Duration::minutes(minutes);
        let mut state = QueueState::default();
        for (n, branch) in ["aura/a", "aura/b", "aura/c", "aura/d"].iter().enumerate() {
            let push = QueuedPush {
                branch: (*branch).to_string(),
                head: format!("{branch}-head"),
                remote: Some("origin".to_string()),
            };
            let origin = Origin::default();
            let minutes = i64::try_from(n).unwrap_or_default();
            state.enqueue(MergeRequest { push, origin }, at(minutes));
        }
        let order = ["q4", "q3", "q2", "q1"];
        assert_eq!(listed(&state), order, "queued");

        let batch: Vec<_> = state
            .claim_batch(3, at(10))
            .into_iter()
            .map(|e| e.id)
            .collect();
        assert_eq!(batch.len(), 3);
        assert_eq!(listed(&state), order, "in a batch");
        state.release(
            &batch,
            "its batch of 3 failed; testing fewer together",
            at(20),
        );
        assert_eq!(listed(&state), order, "the batch split");

        let first = state.claim_next(at(21)).expect("q1 runs alone").id;
        let merged = RunOutcome::Merged {
            merged: "abc".to_string(),
            note: String::new(),
            pr: None,
        };
        state.finish(&first, merged, at(30));
        assert_eq!(listed(&state), order, "q1 landed");
        let second = state.claim_next(at(31)).expect("q2 runs alone").id;
        let failed = RunOutcome::Failed(Failure::new(FailureKind::Check, "cargo test failed"));
        state.finish(&second, failed, at(40));
        assert_eq!(listed(&state), order, "q2 failed");
    }

    #[test]
    fn entries_queued_at_the_same_time_list_the_higher_id_first() {
        let now = chrono::Utc::now();
        let mut state = QueueState::default();
        for branch in ["aura/a", "aura/b", "aura/c"] {
            let push = QueuedPush {
                branch: branch.to_string(),
                head: format!("{branch}-head"),
                remote: None,
            };
            state.enqueue(
                MergeRequest {
                    push,
                    origin: Origin::default(),
                },
                now,
            );
        }
        state.entries.swap(0, 2);
        assert_eq!(listed(&state), ["q3", "q2", "q1"]);
    }
}
