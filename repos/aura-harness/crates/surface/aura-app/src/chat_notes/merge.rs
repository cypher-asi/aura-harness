//! Reading notes into a chat: one entry's note, and the notes put among
//! the history by time.

use super::{FoldedKind, Note};
use aura_ui::events::MessageData;

/// The note of one entry, `note`, when it is no console's update.
pub(super) fn single(note: &Note) -> Option<FoldedKind> {
    Some(match note {
        Note::Notice { text } => FoldedKind::Notice(text.clone()),
        Note::Command { command, dir } => FoldedKind::Command(command.clone(), dir.clone()),
        Note::Moved {
            text,
            to,
            sent_at_ms,
        } => FoldedKind::Moved {
            text: text.clone(),
            to: to.clone(),
            sent_at_ms: *sent_at_ms,
        },
        Note::Boot { .. } => return None,
    })
}

/// `history` with `notes` among it, each after the messages sent before
/// or with it, the newest `limit` kept.
#[must_use]
pub fn interleave(
    history: Vec<MessageData>,
    notes: Vec<MessageData>,
    limit: usize,
) -> Vec<MessageData> {
    let mut merged = Vec::with_capacity(history.len() + notes.len());
    let mut notes = notes.into_iter().peekable();
    for message in history {
        if let Some(at) = message.timestamp_ms {
            while let Some(note) = notes.next_if(|note| note.timestamp_ms.is_some_and(|t| t < at)) {
                merged.push(note);
            }
        }
        merged.push(message);
    }
    merged.extend(notes);
    let skip = merged.len().saturating_sub(limit);
    merged.into_iter().skip(skip).collect()
}
