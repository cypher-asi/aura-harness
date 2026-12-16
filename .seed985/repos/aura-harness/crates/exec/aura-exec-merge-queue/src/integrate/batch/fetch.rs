//! Fetching a batch: the target and every entry's branch, each into a
//! ref of its own under `refs/aura-queue/batch/`.
//!
//! Git refuses a whole fetch when one of the refs it is asked for is
//! missing on the remote, and names only the first. A branch can go
//! missing while its entry waits: GitHub deletes it once its PR is merged
//! by hand, or by a push to the target that held its commits (two "ghost"
//! entries failed every batch they were in that way for 35 minutes on
//! 2026-12-06).
//!
//! ## Invariants
//!
//! - A missing branch drops only its own entry from the fetch: the remote
//!   is asked once which of the batch's branches it has (`ls-remote`), and
//!   the others are fetched again.
//! - A missing entry has no ref under `refs/aura-queue/batch/`: the one an
//!   earlier batch left at its index is deleted, so nothing reads another
//!   entry's commit as its own.
//! - A missing target still fails the batch, whose first entry then runs
//!   on its own, which creates the target or holds.

use super::BATCH_REF;
use crate::entry::MergeEntry;
use crate::error::QueueError;
use crate::git;
use crate::integrate::trouble::runner_hold;
use crate::integrate::{GitIntegrator, Step, Stop, TARGET_REF};
use crate::report::FailureKind;

/// What a batch's fetch found.
pub(in crate::integrate) struct Fetched {
    /// The target's tip
    pub(in crate::integrate) target: String,
    /// The places, among the entries fetched, of those whose branch the
    /// remote no longer has
    pub(in crate::integrate) missing: Vec<usize>,
}

impl GitIntegrator {
    /// Fetch the target and every entry's branch; returns the target's
    /// tip and which entries' branches are gone. Without a remote, the
    /// local target's tip.
    pub(in crate::integrate) async fn fetch_batch(&self, entries: &[MergeEntry]) -> Step<Fetched> {
        let target = &self.config.target;
        let remote = entries.first().and_then(|entry| entry.remote.as_deref());
        let (reference, missing) = match remote {
            Some(remote) => (
                TARGET_REF.to_string(),
                self.fetch_present(remote, entries).await?,
            ),
            None => (format!("refs/heads/{target}"), Vec::new()),
        };
        let tip = self.resolve(&reference).await?.ok_or_else(|| {
            Stop::fail(
                FailureKind::Other,
                format!("the target branch {target} does not exist"),
            )
        })?;
        self.facts().base = Some(tip.clone());
        Ok(Fetched {
            target: tip,
            missing,
        })
    }

    /// Fetch the target and the branches of `entries` that `remote` has;
    /// returns the places of those it lacks.
    async fn fetch_present(&self, remote: &str, entries: &[MergeEntry]) -> Step<Vec<usize>> {
        let all: Vec<usize> = (0..entries.len()).collect();
        let Err(error) = self.fetch_branches(remote, entries, &all).await else {
            return Ok(Vec::new());
        };
        let target = &self.config.target;
        if !lacks_some_ref(&error) {
            return Err(Stop::from(error));
        }
        let target_ref = format!("refs/heads/{target}");
        let mut asked = vec!["ls-remote".to_string(), remote.to_string(), target_ref];
        asked.extend(entries.iter().map(|e| format!("refs/heads/{}", e.branch)));
        let asked: Vec<&str> = asked.iter().map(String::as_str).collect();
        let listed = self.remote_ok(&asked).await?;
        if !lists(&listed, target) {
            return Err(Stop::fail(
                FailureKind::Other,
                format!("the remote has no branch {target}; the entries run one at a time"),
            ));
        }
        let missing = missing_branches(&listed, entries);
        if missing.is_empty() {
            return Err(Stop::Hold(Box::new(runner_hold(
                format!(
                    "the runner could not fetch a batch's branches, which {remote} still lists"
                ),
                None,
                Some(error.to_string()),
            ))));
        }
        let present: Vec<usize> = all.into_iter().filter(|i| !missing.contains(i)).collect();
        self.fetch_branches(remote, entries, &present).await?;
        for index in &missing {
            let entry = entries
                .get(*index)
                .map(|e| e.id.as_str())
                .unwrap_or_default();
            tracing::info!(%entry, "An entry's branch is gone from the remote; the batch is fetched without it");
            let stale = format!("{BATCH_REF}/{index}");
            git::run(
                &self.repo.top,
                &["update-ref", "-d", &stale],
                self.config.git_timeout,
            )
            .await?;
        }
        Ok(missing)
    }

    /// One fetch of the target and the branches of `entries` at `places`.
    async fn fetch_branches(
        &self,
        remote: &str,
        entries: &[MergeEntry],
        places: &[usize],
    ) -> Result<(), QueueError> {
        let target = &self.config.target;
        let mut specs = vec![format!("+refs/heads/{target}:{TARGET_REF}")];
        for index in places {
            if let Some(entry) = entries.get(*index) {
                specs.push(format!("+refs/heads/{}:{BATCH_REF}/{index}", entry.branch));
            }
        }
        let mut args: Vec<&str> = git::FETCH_ARGS.to_vec();
        args.push(remote);
        args.extend(specs.iter().map(String::as_str));
        self.remote_ok(&args).await.map(drop)
    }
}

/// Whether a fetch failed because the remote lacks a ref it was asked for.
fn lacks_some_ref(error: &QueueError) -> bool {
    matches!(error, QueueError::Git { reason, .. } if reason.contains("couldn't find remote ref"))
}

/// Whether `ls-remote`'s output `listed` has branch `branch`.
fn lists(listed: &str, branch: &str) -> bool {
    let wanted = format!("refs/heads/{branch}");
    listed
        .lines()
        .filter_map(|line| line.split_whitespace().nth(1))
        .any(|listed_ref| listed_ref == wanted)
}

/// The places of the `entries` whose branch `ls-remote`'s output `listed`
/// doesn't have.
pub(super) fn missing_branches(listed: &str, entries: &[MergeEntry]) -> Vec<usize> {
    entries
        .iter()
        .enumerate()
        .filter(|(_, entry)| !lists(listed, &entry.branch))
        .map(|(index, _)| index)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::entry::{MergeRequest, Origin, QueuedPush};
    use crate::state::QueueState;

    fn entries(branches: &[&str]) -> Vec<MergeEntry> {
        let mut state = QueueState::default();
        for branch in branches {
            let push = QueuedPush {
                branch: (*branch).to_string(),
                head: format!("h-{branch}"),
                remote: Some("origin".to_string()),
            };
            let origin = Origin::default();
            state.enqueue(MergeRequest { push, origin }, chrono::Utc::now());
        }
        state.entries
    }

    #[test]
    fn the_entries_whose_branch_the_remote_no_longer_lists_are_missing() {
        let batch = entries(&["aura/a", "aura/b", "aura/c", "aura/ab"]);
        let listed = "1111\trefs/heads/main\n2222\trefs/heads/aura/a\n\
                      3333\trefs/heads/aura/abc\n4444\trefs/heads/aura/c\n";
        assert_eq!(missing_branches(listed, &batch), [1, 3]);
        assert!(lists(listed, "main"));
        assert!(!lists(listed, "aura"), "a name is matched whole");
        assert_eq!(missing_branches("", &batch), [0, 1, 2, 3]);
    }

    #[test]
    fn only_a_missing_ref_is_read_as_a_branch_that_is_gone() {
        let git = |reason: &str| QueueError::Git {
            command: "fetch".to_string(),
            reason: reason.to_string(),
        };
        let missing = git("fatal: couldn't find remote ref refs/heads/aura/b");
        assert!(lacks_some_ref(&missing));
        assert!(!lacks_some_ref(&git("fatal: unable to access: timeout")));
    }
}
