//! Taking in another queue's entries at a hand-off.

use super::{MergeQueue, QueueEvent};
use crate::entry::MergeEntry;
use crate::error::QueueError;
use chrono::Utc;

impl MergeQueue {
    /// Take in `entries` from another queue of the same repo
    /// ([`crate::QueueState::import`]) and wake the processor; returns how
    /// many changed.
    ///
    /// # Errors
    /// The queue can't be saved.
    pub async fn import(&self, entries: Vec<MergeEntry>) -> Result<usize, QueueError> {
        let changed = self
            .change(move |state| state.import(entries, Utc::now()))
            .await?;
        if changed > 0 {
            self.inner.wake.notify_one();
            self.announce(QueueEvent::Changed);
        }
        Ok(changed)
    }
}
