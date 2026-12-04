//! Mirroring the queue a cloud runner lands into the hub's
//! (`docs/merge-queue-runner.md` §4): the runner's record of each entry
//! is the truth, under the hub's id.
//!
//! ## Invariants
//!
//! - The hub names entries: a mirrored entry keeps the hub's id, and one
//!   the hub lacks keeps the runner's only when the hub never gave it.
//! - The runner's run shows as running, marked [`MergeEntry::tested_by`],
//!   with when it started; the hub's processor never recovers it, and
//!   puts it back to wait only when it lands itself
//!   ([`QueueState::take_back_mirrored_runs`]). The hub finishes it only
//!   once the target holds its head and the runner still reports it
//!   running ([`QueueState::finish_landed_mirror`]).
//! - A finish on the hub is never undone, and a mirror with no news
//!   changes nothing.
//! - A branch has at most one waiting entry: older pushes waiting beside
//!   it are retired as superseded by the newest.

use super::{Imported, QueueState, RunOutcome};
use crate::entry::{EntryId, MergeEntry, MergeStatus};
use crate::report::{Failure, FailureKind};
use chrono::{DateTime, Utc};

/// What a mirrored run the runner no longer reports says.
const LOST_RUN: &str = "the cloud runner stopped testing it; queued again";

impl QueueState {
    /// Mirror `entries`, the queue of the cloud runner holding the lease
    /// as `owner`, at `now`. Returns what changed: entries added (under
    /// this queue's ids) and entries that finished there.
    pub fn mirror(
        &mut self,
        entries: Vec<MergeEntry>,
        owner: &str,
        now: DateTime<Utc>,
    ) -> Imported {
        let mut imported = Imported::default();
        let mut running: Vec<EntryId> = Vec::new();
        for theirs in entries {
            let is_running = theirs.status == MergeStatus::Running;
            let id = match self.match_of(&theirs) {
                Some(found) => self.follow(found, theirs, owner, &mut imported),
                None if self.cleared_away(&theirs) => None,
                None => Some(self.add_mirrored(theirs, owner, &mut imported)),
            };
            if let (true, Some(id)) = (is_running, id) {
                running.push(id);
            }
        }
        self.drop_lost_runs(&running, now, &mut imported);
        self.retire_duplicates(now, &mut imported);
        imported
    }

    /// The entry here `theirs` is: the same id of the same branch, else
    /// the same push, else the branch's waiting entry when it waits too.
    fn match_of(&self, theirs: &MergeEntry) -> Option<usize> {
        let same_id = self
            .entries
            .iter()
            .position(|entry| entry.id == theirs.id && entry.branch == theirs.branch);
        let same_push = || {
            self.entries
                .iter()
                .rposition(|entry| entry.branch == theirs.branch && entry.head == theirs.head)
        };
        if let Some(at) = same_id.or_else(same_push) {
            return Some(at);
        }
        if theirs.status != MergeStatus::Queued {
            return None;
        }
        self.entries
            .iter()
            .rposition(|entry| entry.branch == theirs.branch && entry.status == MergeStatus::Queued)
    }

    /// Make the entry at `at` the runner's record `theirs`,
    /// unless it finished here or is a newer push the runner is yet to
    /// get. Returns its id.
    fn follow(
        &mut self,
        at: usize,
        theirs: MergeEntry,
        owner: &str,
        imported: &mut Imported,
    ) -> Option<EntryId> {
        let ours = self.entries.get_mut(at)?;
        let id = ours.id.clone();
        if ours.status.is_finished() || is_newer_push(ours, &theirs) {
            return Some(id);
        }
        let followed = as_mirrored(theirs, ours, owner);
        if followed != *ours {
            if followed.status.is_finished() {
                imported.finished.push(followed.clone());
            }
            *ours = followed;
            imported.changed += 1;
        }
        Some(id)
    }

    /// Add `theirs`, an entry this queue lacks, at the end: under its own
    /// id when this queue never gave it, else under a new one. One that
    /// finished there is history here, announced to no one.
    fn add_mirrored(
        &mut self,
        mut theirs: MergeEntry,
        owner: &str,
        imported: &mut Imported,
    ) -> EntryId {
        let free = theirs
            .id
            .seq()
            .filter(|seq| *seq >= self.next_seq && !self.has_id(&theirs.id));
        match free {
            Some(seq) => self.next_seq = seq + 1,
            None => {
                theirs.id = EntryId::from_seq(self.next_seq);
                self.next_seq += 1;
            }
        }
        theirs.tested_by = (theirs.status == MergeStatus::Running).then(|| owner.to_string());
        let id = theirs.id.clone();
        imported.added.push(id.clone());
        self.entries.push(theirs);
        imported.changed += 1;
        id
    }

    /// Whether an entry here has `id`.
    pub(super) fn has_id(&self, id: &EntryId) -> bool {
        self.entries.iter().any(|entry| &entry.id == id)
    }

    /// Put back to wait each mirrored run not in `running`, the runs the
    /// runner reports now.
    fn drop_lost_runs(&mut self, running: &[EntryId], now: DateTime<Utc>, imported: &mut Imported) {
        for entry in &mut self.entries {
            let lost = entry.status == MergeStatus::Running
                && entry.tested_by.is_some()
                && !running.contains(&entry.id);
            if lost {
                wait_again(entry, now);
                imported.changed += 1;
            }
        }
    }

    /// Before this queue starts a run of its own at `now`: put back to
    /// wait, uncharged, every run it only mirrored. It lands now, so the
    /// runner doesn't. Returns whether any went back.
    pub(super) fn take_back_mirrored_runs(&mut self, now: DateTime<Utc>) -> bool {
        let mut taken = false;
        for entry in &mut self.entries {
            if entry.status == MergeStatus::Running && entry.tested_by.is_some() {
                wait_again(entry, now);
                taken = true;
            }
        }
        taken
    }

    /// Finish the mirrored run `id` at `head` as merged in `merged` at
    /// `now`: the target holds its head, but the runner never reported
    /// it finished. Only a run still mirrored at that head is finished;
    /// returns it, `None` (nothing changed) for any other entry.
    pub fn finish_landed_mirror(
        &mut self,
        id: &EntryId,
        head: &str,
        merged: &str,
        note: String,
        now: DateTime<Utc>,
    ) -> Option<MergeEntry> {
        let entry = self.entries.iter_mut().find(|entry| {
            &entry.id == id
                && entry.head == head
                && entry.status == MergeStatus::Running
                && entry.tested_by.is_some()
        })?;
        entry.tested_by = None;
        let outcome = RunOutcome::Merged {
            merged: merged.to_string(),
            note,
            pr: None,
        };
        self.finish(id, outcome, now)
    }

    /// Retire every waiting entry of a branch but its newest push, as
    /// superseded by it.
    fn retire_duplicates(&mut self, now: DateTime<Utc>, imported: &mut Imported) {
        let newest = self.newest_waiting();
        for entry in &mut self.entries {
            if entry.status != MergeStatus::Queued {
                continue;
            }
            let kept = newest.iter().find(|(branch, _)| *branch == entry.branch);
            let Some((_, kept)) = kept.filter(|(_, kept)| *kept != entry.id) else {
                continue;
            };
            let reason = format!("replaced by {kept}, a newer push of its branch");
            entry.status = MergeStatus::Failed;
            entry.finished_at = Some(now);
            entry.updated_at = Some(now);
            entry.superseded_by = Some(kept.clone());
            entry.detail = Some(reason.clone());
            entry.failure = Some(Failure::new(FailureKind::Cancelled, reason));
            imported.changed += 1;
        }
    }

    /// Each branch with a waiting entry, and its newest waiting push (the
    /// later in the queue when two were pushed at once).
    fn newest_waiting(&self) -> Vec<(String, EntryId)> {
        let mut newest: Vec<(String, EntryId, DateTime<Utc>)> = Vec::new();
        for entry in self
            .entries
            .iter()
            .filter(|e| e.status == MergeStatus::Queued)
        {
            let since = entry.waiting_since();
            match newest
                .iter_mut()
                .find(|(branch, ..)| *branch == entry.branch)
            {
                Some(known) if since >= known.2 => {
                    known.1 = entry.id.clone();
                    known.2 = since;
                }
                Some(_) => {}
                None => newest.push((entry.branch.clone(), entry.id.clone(), since)),
            }
        }
        newest
            .into_iter()
            .map(|(branch, id, _)| (branch, id))
            .collect()
    }
}

/// Whether `ours` waits at a head pushed no earlier than the one `theirs`
/// waits at: a push the runner is yet to get, sent on by the next poll.
fn is_newer_push(ours: &MergeEntry, theirs: &MergeEntry) -> bool {
    ours.status == MergeStatus::Queued
        && theirs.status == MergeStatus::Queued
        && ours.head != theirs.head
        && ours.waiting_since() >= theirs.waiting_since()
}

/// `theirs` as this queue keeps it in place of `ours`: under our id, with
/// our recorded files and origin when it has none, marked as tested by
/// `owner` while it runs.
fn as_mirrored(theirs: MergeEntry, ours: &MergeEntry, owner: &str) -> MergeEntry {
    let mut mirrored = MergeEntry {
        id: ours.id.clone(),
        ..theirs
    };
    if mirrored.files.is_empty() && mirrored.head == ours.head {
        mirrored.files.clone_from(&ours.files);
    }
    if mirrored.origin.agent.is_none() && ours.origin.agent.is_some() {
        mirrored.origin.clone_from(&ours.origin);
    }
    mirrored.tested_by = (mirrored.status == MergeStatus::Running).then(|| owner.to_string());
    mirrored
}

/// Put a mirrored run back to wait at `now`, uncharged.
fn wait_again(entry: &mut MergeEntry, now: DateTime<Utc>) {
    entry.status = MergeStatus::Queued;
    entry.started_at = None;
    entry.tested_by = None;
    entry.updated_at = Some(now);
    entry.attempts = entry.attempts.saturating_sub(1);
    entry.detail = Some(LOST_RUN.to_string());
}

#[cfg(test)]
mod tests;
