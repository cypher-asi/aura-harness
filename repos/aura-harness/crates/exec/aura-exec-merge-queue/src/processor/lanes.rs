//! What a lane host asks of the queues it runs ([`crate::lanes`]): the
//! next id each would give, and merged entries given back when a lane is
//! rebuilt.

use super::{MergeQueue, QueueEvent};
use crate::entry::EntryId;
use crate::error::QueueError;
use chrono::Utc;

impl MergeQueue {
    /// The sequence number of the next id this queue would give, as the
    /// file has it now.
    ///
    /// # Errors
    /// The queue file can't be read or written.
    pub async fn next_seq(&self) -> Result<u64, QueueError> {
        self.change(|state| state.next_seq).await
    }

    /// Put the merged entries `ids` back in their places, saying `why`
    /// ([`crate::QueueState::reopen`]), and wake the processor; returns
    /// the ids that went back.
    ///
    /// # Errors
    /// The queue can't be saved; nothing went back then.
    pub async fn reopen(&self, ids: Vec<EntryId>, why: &str) -> Result<Vec<EntryId>, QueueError> {
        let why = why.to_string();
        let reopened = self
            .change(move |state| state.reopen(&ids, &why, Utc::now()))
            .await?;
        if !reopened.is_empty() {
            self.announce(QueueEvent::Changed);
            self.inner.wake.notify_one();
        }
        Ok(reopened)
    }
}
