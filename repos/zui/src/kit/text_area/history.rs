//! Undo and redo. Each step keeps its edits both ways and the selection
//! before and after, never a copy of the text, so a long history of a
//! large note stays small. Typing coalesces: an insertion right where
//! the last typed one ended joins its step, until a newline.

use super::{Edit, Origin, Transaction};

#[derive(Debug, Clone, PartialEq, Eq)]
struct Step {
    forward: Vec<Edit>,
    backward: Vec<Edit>,
    before: (usize, usize),
    after: (usize, usize),
    typing: bool,
}

/// Most steps kept; older ones drop off.
const LIMIT: usize = 500;

/// The undo and redo stacks.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub(super) struct History {
    undo: Vec<Step>,
    redo: Vec<Step>,
}

impl History {
    /// Record a step: `forward` turned the text into what it is,
    /// `backward` turns it back; the selection was `before` and is
    /// `after`.
    pub(super) fn record(
        &mut self,
        (forward, backward): (Vec<Edit>, Vec<Edit>),
        (before, after): ((usize, usize), (usize, usize)),
        origin: Origin,
    ) {
        self.redo.clear();
        let typing = origin == Origin::Typing && is_plain_insert(&forward);
        if typing {
            if let Some(last) = self.undo.last_mut().filter(|last| joins(last, &forward)) {
                extend(last, &forward[0], after);
                return;
            }
        }
        self.undo.push(Step {
            forward,
            backward,
            before,
            after,
            typing,
        });
        if self.undo.len() > LIMIT {
            self.undo.remove(0);
        }
    }

    /// The step to undo, as a transaction, moved to redo.
    pub(super) fn undo(&mut self) -> Option<Transaction> {
        let step = self.undo.pop()?;
        let tx = transaction(&step.backward, step.before);
        self.redo.push(step);
        Some(tx)
    }

    /// The step to redo, as a transaction, moved back to undo.
    pub(super) fn redo(&mut self) -> Option<Transaction> {
        let step = self.redo.pop()?;
        let tx = transaction(&step.forward, step.after);
        self.undo.push(step);
        Some(tx)
    }

    /// Forget everything.
    pub(super) fn clear(&mut self) {
        *self = Self::default();
    }
}

fn transaction(edits: &[Edit], (anchor, head): (usize, usize)) -> Transaction {
    Transaction {
        edits: edits.to_vec(),
        anchor,
        head,
    }
}

fn is_plain_insert(edits: &[Edit]) -> bool {
    matches!(edits, [edit] if edit.range.is_empty() && !edit.insert.contains('\n'))
}

/// Whether insertion `forward` follows on from `last`'s typing.
fn joins(last: &Step, forward: &[Edit]) -> bool {
    let (Some(previous), Some(next)) = (last.forward.first(), forward.first()) else {
        return false;
    };
    last.typing && next.range.start == previous.range.start + previous.insert.len()
}

/// `last` with `next` typed after it.
fn extend(last: &mut Step, next: &Edit, after: (usize, usize)) {
    if let (Some(forward), Some(backward)) = (last.forward.first_mut(), last.backward.first_mut()) {
        forward.insert.push_str(&next.insert);
        backward.range.end += next.insert.len();
    }
    last.after = after;
}
