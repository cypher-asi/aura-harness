//! Asking again about fallback records as they fall due, with backoff.

use super::ReleaseFeed;
use crate::classify::classify;
use crate::landing::Landing;
use aura_core_types::release_feed::{Reclassify, ReleaseRecord};
use aura_core_types::time::now_ms;
use std::time::Duration;
use tracing::{info, warn};

/// Model calls made for a record before its fallback is kept as final.
pub const MAX_ATTEMPTS: u32 = 10;

const MINUTE: u64 = 60;
const HOUR: u64 = 60 * MINUTE;

/// How long after its `attempts`th failed call a record is asked about
/// again: 10 minutes, then 1 hour, 6 hours, then every 24 hours; `None`
/// from [`MAX_ATTEMPTS`] on, when its fallback is final.
#[must_use]
pub fn backoff(attempts: u32) -> Option<Duration> {
    let secs = match attempts {
        0 => 0,
        1 => 10 * MINUTE,
        2 => HOUR,
        3 => 6 * HOUR,
        n if n < MAX_ATTEMPTS => 24 * HOUR,
        _ => return None,
    };
    Some(Duration::from_secs(secs))
}

/// When a record that failed `attempts` times is asked about again.
pub(super) fn next(attempts: u32) -> Option<Reclassify> {
    let wait = backoff(attempts)?;
    let wait_ms = u64::try_from(wait.as_millis()).unwrap_or(u64::MAX);
    Some(Reclassify {
        attempts,
        due_ms: now_ms().saturating_add(wait_ms),
    })
}

/// How many due records are read per one this feed may ask about: the
/// store lists every repo's, and this feed asks only about its own.
const DUE_SCAN_FACTOR: usize = 5;

impl ReleaseFeed {
    /// Ask the model again about this repo's records due by `now_ms`, at
    /// most [`super::Limits::retries_per_pass`] of them, one at a time.
    /// A record classified is upgraded in place; one that fails again is
    /// due later, or final after [`MAX_ATTEMPTS`]. Returns how many were
    /// classified.
    pub async fn retry_due(&self, now_ms: u64) -> usize {
        let wanted = self.limits.retries_per_pass;
        let store = self.store.clone();
        let scan = wanted.saturating_mul(DUE_SCAN_FACTOR);
        let due = match tokio::task::spawn_blocking(move || store.due(now_ms, scan)).await {
            Ok(Ok(due)) => due,
            Ok(Err(error)) => {
                warn!(%error, "Could not list due release records");
                return 0;
            }
            Err(error) => {
                warn!(%error, "The release feed read stopped");
                return 0;
            }
        };
        let mine = due
            .into_iter()
            .filter(|record| record.repo == self.repo.name)
            .take(wanted);
        let mut classified = 0;
        for record in mine {
            if self.retry(&record).await {
                classified += 1;
            }
        }
        classified
    }

    /// Ask again about `due`; whether the model classified it.
    async fn retry(&self, due: &ReleaseRecord) -> bool {
        let Some(_claim) = self.claim(&due.merge_commit) else {
            return false;
        };
        let Some(record) = self.stored(&due.merge_commit).await else {
            return false;
        };
        let Some(waiting) = record.reclassify.filter(|_| !record.is_classified()) else {
            return false;
        };
        let landing = landing_of(&record);
        let input = self.input_of(&landing).await;
        let answer = classify(
            self.classifier.as_ref(),
            &landing,
            &input,
            self.limits.model,
        )
        .await;
        let classified = answer.is_ok();
        let updated = self.record_of(
            &landing,
            &input,
            answer.map_err(|e| e.reason()),
            waiting.attempts,
        );
        info!(
            commit = %record.merge_commit,
            kind = %updated.kind,
            classified,
            attempts = waiting.attempts + 1,
            final_fallback = !classified && updated.reclassify.is_none(),
            "Release feed asked again"
        );
        self.write(updated, false).await;
        classified
    }
}

/// The landing a stored record was made of.
fn landing_of(record: &ReleaseRecord) -> Landing {
    Landing {
        commit: record.merge_commit.clone(),
        landed_ms: record.landed_ms,
        branch: record.branch.clone(),
        entry: record.entry.clone(),
        pr: record.pr,
        author: record.author.clone(),
        subject: record.title.clone(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_backoff_grows_then_stops_at_the_last_attempt() {
        let minutes = |n| backoff(n).map(|wait| wait.as_secs() / 60);
        assert_eq!(minutes(1), Some(10));
        assert_eq!(minutes(2), Some(60));
        assert_eq!(minutes(3), Some(360));
        assert_eq!(minutes(4), Some(1440));
        assert_eq!(minutes(MAX_ATTEMPTS - 1), Some(1440));
        assert_eq!(backoff(MAX_ATTEMPTS), None);
        assert!(next(MAX_ATTEMPTS).is_none());
        let due = next(1).unwrap();
        assert_eq!(due.attempts, 1);
        assert!(due.due_ms > now_ms());
    }
}
