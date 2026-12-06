//! Claimed entries whose commit is on the target already: each landed
//! outside the queue (main pushed by hand, another branch holding it),
//! and its branch is often deleted with its PR. Run alone, such an entry
//! ends in a moment as merged, with nothing to test. Left in a batch, it
//! cut the chain, or failed the batch's fetch when its branch was gone,
//! and every batch it was in ran only its first entry
//! (`docs/merge-queue-runner.md` §10, q1255 and q1259 on 2026-12-06).
//!
//! ## Invariants
//!
//! - An entry leaves a batch only when the target holds its commit. It
//!   then runs as on its own ([`Processor::run_one`]), which records it
//!   merged and pushes nothing.
//! - The planner hears nothing of these runs: nothing was tested.
//! - A run that holds the queue puts every entry not yet run back,
//!   uncharged, as a held batch would.

use super::{Processor, LANDED_CHECK};
use crate::entry::{EntryId, MergeEntry, MergeStatus};
use crate::error::QueueError;

impl Processor {
    /// Run the claimed `entries`, two or more: each the target holds
    /// already on its own first, then the rest as a batch of `size`, or
    /// alone when one is left. Returns the entries that finished (or
    /// were held).
    ///
    /// # Errors
    /// The queue can't be saved.
    pub(super) async fn run_claimed(
        &self,
        entries: Vec<MergeEntry>,
        size: usize,
    ) -> Result<Vec<MergeEntry>, QueueError> {
        let integrator = &self.queue.inner.integrator;
        let landed = tokio::time::timeout(LANDED_CHECK, integrator.already_landed(&entries))
            .await
            .unwrap_or_default();
        if landed.is_empty() {
            return self.run_batch(entries, size).await;
        }
        let (mut done, rest): (Vec<MergeEntry>, Vec<MergeEntry>) = entries
            .into_iter()
            .partition(|entry| landed.contains(&entry.id));
        let named: Vec<&str> = done.iter().map(|entry| entry.id.as_str()).collect();
        tracing::info!(entries = %named.join(", "), "On the target already; each runs on its own before the batch");
        done.reverse();
        let mut finished = Vec::new();
        while let Some(entry) = done.pop() {
            let Some(ended) = self.run_one(entry).await? else {
                continue;
            };
            let held = ended.status == MergeStatus::Queued;
            finished.push(ended);
            if held {
                let ids: Vec<EntryId> = done
                    .iter()
                    .chain(&rest)
                    .map(|entry| entry.id.clone())
                    .collect();
                self.put_back(ids, "queued again; the queue holds".to_string())
                    .await?;
                return Ok(finished);
            }
        }
        let more = match rest.len() {
            0 => Vec::new(),
            1 => self.step_one(rest).await?,
            _ => self.run_batch(rest, size).await?,
        };
        finished.extend(more);
        Ok(finished)
    }
}

#[cfg(test)]
mod tests;
