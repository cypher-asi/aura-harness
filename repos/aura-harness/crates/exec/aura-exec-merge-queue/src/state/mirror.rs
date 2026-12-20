//! Mirroring the queue a cloud runner lands into the hub's
//! (`docs/merge-queue-runner.md` §4): the runner's record of each entry
//! is the truth, under the runner's id.
//!
//! ## Invariants
//!
//! - The runner names entries: a mirrored entry takes the runner's id
//!   ([`QueueState::take_name`]), and one the hub lacks keeps it. Only a
//!   running or finished hub entry holding that id, from before the
//!   runner named every entry, keeps it ([`Imported::kept_ids`]); a newer
//!   push the runner is yet to get keeps the hub's provisional id.
//! - The runner's run shows as running, marked [`MergeEntry::tested_by`],
//!   with when it started, and keeps the mark once it finished there, so
//!   a landing of the runner's never reads as this computer's; the hub's
//!   processor never recovers it, and
//!   puts it back to wait only when it lands itself
//!   ([`QueueState::take_back_mirrored_runs`]). The hub finishes it only
//!   once the target holds its head and the runner still reports it
//!   running ([`QueueState::finish_landed_mirror`]).
//! - A finish on the hub is never undone, and a mirror with no news
//!   changes nothing. There are two exceptions, both the runner's word.
//!   A failure of a run on the runner that the runner queued again since
//!   (a requeue keeps the id) follows the runner, so the hub doesn't
//!   show it failed while it runs or after it landed
//!   ([`reopened_there`]). And a push the runner reports merged shows
//!   merged, and is announced as merged, whatever failure or cancel the
//!   hub's copy holds for it ([`landed_there`]): it is on the target.
//!   A cancel the hub made while the runner couldn't be told is sent to
//!   it before the mirror ([`QueueState::act_unsent`]), so this is only
//!   for one that came too late.
//! - A branch has at most one waiting entry: older pushes waiting beside
//!   it are retired as superseded by the newest.
//! - Whether the target is broken is the runner's to say: the hub's
//!   report is the runner's, or none ([`QueueState::mirror_broken`]). The
//!   hub never tests the target while the runner lands, so a report of
//!   its own from before would outlive the break. Its hold by hand stays
//!   its own.

use super::{Imported, Naming, QueueState, RunOutcome};
use crate::entry::{EntryId, MergeEntry, MergeStatus};
use crate::report::{Failure, FailureKind, Hold, HoldKind};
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
                None if self.cleared_away(&theirs) || self.archived_away(&theirs) => None,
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

    /// Take the broken-target report of the runner that lands: its
    /// `hold` when that is one, else none. Whether it changed.
    pub fn mirror_broken(&mut self, hold: Option<&Hold>) -> bool {
        let theirs = hold
            .filter(|hold| hold.kind == HoldKind::TargetBroken)
            .cloned();
        let changed = self.broken != theirs;
        self.broken = theirs;
        changed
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
    /// unless it finished here (and the runner neither queued it again
    /// nor landed it) or is a newer push the runner is yet to get. One
    /// the runner queued again goes to the end, as it does there.
    /// Returns its id.
    fn follow(
        &mut self,
        at: usize,
        theirs: MergeEntry,
        owner: &str,
        imported: &mut Imported,
    ) -> Option<EntryId> {
        let ours = self.entries.get(at)?;
        let reopened = reopened_there(ours, &theirs);
        let finish_stays = !reopened && !landed_there(ours, &theirs);
        let landing_here = ours.status == MergeStatus::Running && ours.tested_by.is_none();
        if landing_here
            || (ours.status.is_finished() && finish_stays)
            || is_newer_push(ours, &theirs)
        {
            return Some(ours.id.clone());
        }
        let at = if reopened {
            let entry = self.entries.remove(at);
            self.entries.push(entry);
            self.entries.len() - 1
        } else {
            at
        };
        self.name_as(at, &theirs.id, imported);
        let ours = self.entries.get_mut(at)?;
        let id = ours.id.clone();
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

    /// Give the entry at `at` the runner's id `name` when it can, noting
    /// in `imported` a rename and a name it can't take.
    fn name_as(&mut self, at: usize, name: &EntryId, imported: &mut Imported) {
        let ours = self.entries.get(at).map(|entry| entry.id.clone());
        match self.take_name(at, name) {
            Naming::Taken => imported.changed += 1,
            Naming::Clash => imported
                .kept_ids
                .extend(ours.map(|ours| (ours, name.clone()))),
            Naming::Same | Naming::Fixed => {}
        }
    }

    /// Add `theirs`, an entry this queue lacks, at the end, under the
    /// runner's id: a waiting entry here that has it moves to a new one.
    /// Only when a running or finished entry here has it does `theirs`
    /// get a new id of this queue. One that finished there is history
    /// here, announced to no one.
    fn add_mirrored(
        &mut self,
        mut theirs: MergeEntry,
        owner: &str,
        imported: &mut Imported,
    ) -> EntryId {
        if theirs.id.seq().is_some() && self.free_name(&theirs.id) {
            self.count_past(&theirs.id);
        } else {
            let fresh = EntryId::from_seq(self.next_seq);
            self.next_seq += 1;
            imported.kept_ids.push((fresh.clone(), theirs.id.clone()));
            theirs.id = fresh;
        }
        theirs.tested_by = ran_there(&theirs).then(|| owner.to_string());
        let id = theirs.id.clone();
        imported.added.push(id.clone());
        self.entries.push(theirs);
        imported.changed += 1;
        id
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
        let mirrored = self.entries.iter().any(|entry| {
            &entry.id == id
                && entry.head == head
                && entry.status == MergeStatus::Running
                && entry.tested_by.is_some()
        });
        if !mirrored {
            return None;
        }
        // It ran on the runner: it keeps naming it once it is finished.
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

/// Whether `ours`, a failure of a run on the runner, was queued again
/// there since: the runner's record `theirs` of the same push changed
/// after it and no longer reads as that failure. Only a run on the
/// runner reopens; a failure or landing of this queue's own stays.
fn reopened_there(ours: &MergeEntry, theirs: &MergeEntry) -> bool {
    ours.status == MergeStatus::Failed
        && ours.tested_by.is_some()
        && ours.head == theirs.head
        && theirs.status != MergeStatus::Failed
        && theirs.changed_at() > ours.changed_at()
}

/// Whether the runner landed the push `ours` failed as here (cancelled,
/// superseded, or a failed run of either queue): its record `theirs` of
/// the same head is merged, so the push is on the target.
fn landed_there(ours: &MergeEntry, theirs: &MergeEntry) -> bool {
    ours.status == MergeStatus::Failed
        && theirs.status == MergeStatus::Merged
        && ours.head == theirs.head
}

/// `theirs` as this queue keeps it in place of `ours`: under our id, with
/// our recorded files and origin when it has none, marked as tested by
/// `owner` while it runs and once it finished after running there.
fn as_mirrored(theirs: MergeEntry, ours: &MergeEntry, owner: &str) -> MergeEntry {
    let mut mirrored = MergeEntry {
        id: ours.id.clone(),
        ..theirs
    };
    if mirrored.files.is_empty() && mirrored.head == ours.head {
        mirrored.files.clone_from(&ours.files);
    }
    if mirrored.commits.is_empty() && mirrored.head == ours.head {
        mirrored.commits.clone_from(&ours.commits);
    }
    if mirrored.origin.agent.is_none() && ours.origin.agent.is_some() {
        mirrored.origin.clone_from(&ours.origin);
    }
    if mirrored.origin.todos.is_empty() {
        mirrored.origin.todos.clone_from(&ours.origin.todos);
    }
    // A runner from before it was recorded drops where the push shipped from.
    if mirrored.origin.shipped_from.is_none() && mirrored.head == ours.head {
        mirrored.origin.shipped_from = ours.origin.shipped_from;
    }
    mirrored.tested_by = ran_there(&mirrored).then(|| owner.to_string());
    mirrored
}

/// Whether the runner's record `theirs` is a run there: one under way,
/// or one that finished after it started. A waiting entry, or one
/// finished without running (cancelled, superseded), ran nowhere.
fn ran_there(theirs: &MergeEntry) -> bool {
    match theirs.status {
        MergeStatus::Running => true,
        MergeStatus::Merged | MergeStatus::Failed => theirs.started_at.is_some(),
        MergeStatus::Queued => false,
    }
}

/// Put a mirrored run back to wait at `now`, uncharged.
fn wait_again(entry: &mut MergeEntry, now: DateTime<Utc>) {
    entry.status = MergeStatus::Queued;
    entry.started_at = None;
    entry.tested_by = None;
    entry.place = None;
    entry.updated_at = Some(now);
    entry.attempts = entry.attempts.saturating_sub(1);
    entry.detail = Some(LOST_RUN.to_string());
}

#[cfg(test)]
mod tests;
