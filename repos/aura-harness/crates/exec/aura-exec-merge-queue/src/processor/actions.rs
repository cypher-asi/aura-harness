//! Changes made to the queue by hand ([`crate::QueueAction`]), done under
//! the queue file's lock like every other change.

use super::{MergeQueue, QueueEvent};
use crate::error::QueueError;
use crate::state::{Acted, QueueAction, Refused};
use chrono::Utc;

impl MergeQueue {
    /// Do `action`, asked by `by`; announce the change and wake the
    /// processor (a resume, a requeue or an unpark may let a run start).
    /// The outer error is the queue file; the inner one the refusal.
    ///
    /// # Errors
    /// The queue can't be saved.
    pub async fn act(
        &self,
        action: QueueAction,
        by: &str,
    ) -> Result<Result<Acted, Refused>, QueueError> {
        let by = by.to_string();
        let done = self
            .change(move |state| state.act(&action, &by, Utc::now()))
            .await?;
        if done.is_ok() {
            self.announce(QueueEvent::Changed);
            self.inner.wake.notify_one();
        }
        Ok(done)
    }

    /// The hold made by hand, as the queue file has it now. Unlike
    /// [`Self::page`] it never falls back to what was seen last: a caller
    /// acting on it (the runner link evening out a runner's hold) must
    /// not resume a queue on a guess.
    ///
    /// # Errors
    /// The queue file can't be read.
    pub async fn paused(&self) -> Result<Option<crate::state::Paused>, QueueError> {
        let store = self.inner.store.clone();
        let (state, _) = super::blocking(move || store.load()).await?;
        Ok(state.paused)
    }
}
