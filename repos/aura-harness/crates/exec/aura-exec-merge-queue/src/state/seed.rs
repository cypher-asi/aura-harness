//! Where a runner's entry ids start (`docs/merge-queue-roadmap.md` §2.2):
//! past every id the target's history names, so a runner on a fresh disk
//! never gives an id a landing on the target already has.
//!
//! A landing names its entry in its merge commit: in the subject
//! (`Merge aura/x (q17) through the merge queue`) and, since ids are the
//! runner's alone, in an `Aura-Queue-Entry: q17 <branch> <head>` trailer
//! ([`ENTRY_TRAILER`]).

use super::QueueState;
use crate::entry::EntryId;

/// The trailer every merge commit of the queue's names its entry in:
/// `Aura-Queue-Entry: <id> <branch> <head>`.
pub(crate) const ENTRY_TRAILER: &str = "Aura-Queue-Entry";
/// What follows the `(qN)` in a merge commit's subject.
const SUBJECT_END: &str = " through the merge queue";

/// The highest entry id that `messages`, the target's commit messages,
/// name; `None` when none names one.
#[must_use]
pub fn highest_landed_id(messages: &str) -> Option<u64> {
    messages.lines().filter_map(id_in_line).max()
}

/// The entry id `line` of a commit message names: a trailer's, or a
/// merge subject's.
fn id_in_line(line: &str) -> Option<u64> {
    let line = line.trim();
    if let Some(rest) = line
        .strip_prefix(ENTRY_TRAILER)
        .and_then(|rest| rest.strip_prefix(':'))
    {
        return EntryId::new(rest.split_whitespace().next()?).seq();
    }
    let before = line.strip_suffix(SUBJECT_END)?.strip_suffix(')')?;
    let (_, id) = before.rsplit_once('(')?;
    EntryId::new(id).seq()
}

impl QueueState {
    /// Move the next id past `landed`, the highest one the target names.
    /// Returns whether it moved.
    pub fn seed_ids(&mut self, landed: u64) -> bool {
        let next = landed.saturating_add(1);
        if self.next_seq >= next {
            return false;
        }
        self.next_seq = next;
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_highest_id_of_subjects_and_trailers_is_found() {
        let log = "\
Merge aura/a-rus1 (q874) through the merge queue

Co-authored-by: n3o <n3o@example.com>
Merge aura/b-rus2 (q12) through the merge queue
Merge aura/c-rus3 (q880) through the merge queue

Aura-Queue-Entry: q880 aura/c-rus3 0123abcd
Some commit that mentions (q9999) in passing
Merge aura/d (hand-made) through the merge queue
Aura-Queue-Entry: q881 aura/e-rus4 4567
";
        assert_eq!(highest_landed_id(log), Some(881));
        assert_eq!(highest_landed_id("Initial commit\n"), None);
        assert_eq!(highest_landed_id(""), None);
    }

    #[test]
    fn the_counter_only_moves_forward() {
        let mut state = QueueState::default();
        assert!(state.seed_ids(41));
        assert_eq!(state.next_seq, 42);
        assert!(!state.seed_ids(10), "never back");
        assert!(!state.seed_ids(41));
        assert_eq!(state.next_seq, 42);
    }
}
