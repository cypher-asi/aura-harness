//! Counting what [`ChatLineCache::update`] lays out, for frame notes.
//! Counting only: nothing here changes what is laid out.

use super::{BlockLines, ChatLineCache};
use crate::app::LayoutNotes;
use std::time::Duration;

impl ChatLineCache {
    /// What the layouts did since this was last asked.
    pub(crate) fn take_notes(&mut self) -> LayoutNotes {
        std::mem::take(&mut self.notes)
    }
}

impl BlockLines {
    /// Code blocks closed so far in the reply this is, while it is laid
    /// out a part at a time.
    pub(super) fn closed_code(&self) -> Option<usize> {
        self.settled.as_ref().map(super::stream::Settled::closed)
    }
}

/// Note `laid`, a block laid out on from how it was: a reply being
/// written (`streamed`) that had `closed` code blocks closed before, or
/// was laid out from its start (`None`); or a group of steps still
/// running.
pub(super) fn laid_on(
    notes: &mut LayoutNotes,
    streamed: bool,
    closed: Option<usize>,
    laid: &BlockLines,
) {
    count_lines(notes, laid);
    if !streamed {
        return;
    }
    let now = laid.closed_code().unwrap_or(0);
    match closed {
        Some(before) => {
            notes.continued += 1;
            notes.closed += now.saturating_sub(before);
        }
        None => {
            notes.restarted += 1;
            notes.closed += now;
        }
    }
}

/// Note `laid`, blocks laid out from nothing, on the layout threads when
/// `threads`.
pub(super) fn laid_afresh(notes: &mut LayoutNotes, laid: &[BlockLines], threads: bool) {
    notes.afresh += laid.len();
    notes.threads |= threads;
    for block in laid {
        count_lines(notes, block);
    }
}

/// Note a layout of `blocks` blocks that took `took`, every one laid out
/// again when `reflowed`.
pub(super) fn updated(notes: &mut LayoutNotes, reflowed: bool, blocks: usize, took: Duration) {
    notes.updates += 1;
    notes.reflowed |= reflowed;
    notes.blocks = blocks;
    notes.took += took;
}

fn count_lines(notes: &mut LayoutNotes, laid: &BlockLines) {
    notes.lines += laid.lines.len();
    if laid.plain.is_some() {
        notes.plain_lines += laid.lines.len();
    }
}
