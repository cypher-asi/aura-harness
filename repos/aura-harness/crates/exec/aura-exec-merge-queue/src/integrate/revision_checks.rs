//! Before a PR landing, poll every tested revision in the same round. A
//! pending result never grants permission to push, even if it disappears.
//! GitHub has no “all checks registered” event. Give providers a bounded
//! registration window even when the first snapshot is empty or green;
//! repositories without CI can then proceed after repeated empty reads.
//!
//! Every round names what the land step waits on in the run's feed
//! ([`crate::live::Feed::wait_on`]): GitHub preparing the test merge,
//! checks still registering, or the first check still pending, by name.
//! One check pending past [`crate::QueueConfig::github_check_limit`]
//! fails the entry with its name, well before the processor would cut
//! the step off for not moving and say nothing of why (r302: GitHub's
//! `cargo test` hung for hours and every land sat until the cut-off).

use super::pull_request::forge_stop;
use super::{GitIntegrator, Step, Stop};
use crate::forge::{Forge, RevisionChecks};
use crate::report::FailureKind;
use std::collections::HashMap;
use std::time::Duration;
use tokio::time::{sleep, timeout, Instant};

struct Revision<'a> {
    number: u64,
    head: &'a str,
    seen_checks: bool,
    first_read: Option<Instant>,
}

/// What one read of a revision's checks found.
#[derive(Debug, PartialEq, Eq)]
enum Read {
    /// Its checks passed, or none came within the grace
    Ready,
    /// GitHub isn't ready to say: it prepares the test merge, or checks
    /// may still register; what the land step waits on
    Settling(String),
    /// The check named is still running
    Pending(String),
}

impl Revision<'_> {
    async fn read(&mut self, forge: &dyn Forge, base: &str, grace: Duration) -> Step<Read> {
        let checks = forge
            .revision_checks(self.number, self.head, base)
            .await
            .map_err(forge_stop)?;
        let settled = grace.is_zero()
            || self
                .first_read
                .is_some_and(|first| first.elapsed() >= grace);
        self.first_read.get_or_insert_with(Instant::now);
        let number = self.number;
        let registering = || Read::Settling(format!("GitHub checks to register on PR #{number}"));
        match checks {
            RevisionChecks::Registering => {
                // A missing test merge doesn't erase CI observed on this head.
                self.first_read = None;
                Ok(Read::Settling(format!(
                    "GitHub to prepare the test merge of PR #{number}"
                )))
            }
            RevisionChecks::HeadMoved => Err(Stop::Moved),
            RevisionChecks::Failed(name) => Err(Stop::fail(
                FailureKind::Check,
                format!(
                    "GitHub check {name} failed on PR #{number} at {}",
                    self.head
                ),
            )),
            RevisionChecks::Empty if settled && !self.seen_checks => Ok(Read::Ready),
            RevisionChecks::Empty => Ok(registering()),
            RevisionChecks::Passed => {
                self.seen_checks = true;
                Ok(if settled { Read::Ready } else { registering() })
            }
            RevisionChecks::Pending(name) => {
                self.seen_checks = true;
                tracing::debug!(pr = number, check = %name, "Waiting for GitHub check");
                Ok(Read::Pending(format!(
                    "GitHub check {name} on PR #{number}"
                )))
            }
        }
    }
}

/// When each GitHub check the land step waited on was first seen
/// pending, to fail one pending past its limit.
#[derive(Default)]
struct PendingSince(HashMap<String, Instant>);

impl PendingSince {
    /// `check` is pending at `now`: how long it has been since first seen.
    fn seen(&mut self, check: &str, now: Instant) -> Duration {
        let first = *self.0.entry(check.to_string()).or_insert(now);
        now.saturating_duration_since(first)
    }
}

/// The failure of a land step whose `check` stayed pending for `waited`.
fn pending_too_long(check: &str, waited: Duration) -> Stop {
    let minutes = waited.as_secs() / 60;
    Stop::fail(
        FailureKind::Check,
        format!(
            "{check} was still pending after {minutes} min, past the queue's limit; nothing \
             landed. The queue's own build and test passed: re-run or fix that check, then \
             queue again"
        ),
    )
}

impl GitIntegrator {
    pub(super) async fn wait_for_checks<'a>(
        &self,
        forge: &dyn Forge,
        base: &str,
        heads: impl IntoIterator<Item = (u64, &'a str)> + Send,
    ) -> Step<()> {
        let mut revisions: Vec<_> = heads
            .into_iter()
            .map(|(number, head)| Revision {
                number,
                head,
                seen_checks: false,
                first_read: None,
            })
            .collect();
        let wait = async {
            let mut pending = PendingSince::default();
            loop {
                match self
                    .read_round(forge, base, &mut revisions, &mut pending)
                    .await?
                {
                    Some(what) => self.feed.wait_on(what),
                    None => return Ok(()),
                }
                sleep(self.config.github_check_interval).await;
            }
        };
        timeout(self.config.check_timeout, wait)
            .await
            .map_err(|_| {
                Stop::fail(
                    FailureKind::Check,
                    "Timed out waiting for GitHub checks; nothing landed",
                )
            })?
    }

    /// One round of reads of every revision: what the land step still
    /// waits on (`None`: nothing). Fails once a check stayed pending past
    /// the limit.
    async fn read_round(
        &self,
        forge: &dyn Forge,
        base: &str,
        revisions: &mut [Revision<'_>],
        pending: &mut PendingSince,
    ) -> Step<Option<String>> {
        let grace = self.config.github_check_grace;
        let mut waits_on = None;
        for revision in revisions {
            let what = match revision.read(forge, base, grace).await? {
                Read::Ready => continue,
                Read::Settling(what) => what,
                Read::Pending(check) => {
                    let waited = pending.seen(&check, Instant::now());
                    if waited >= self.config.github_check_limit {
                        return Err(pending_too_long(&check, waited));
                    }
                    check
                }
            };
            waits_on.get_or_insert(what);
        }
        Ok(waits_on)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_pending_check_is_timed_from_when_it_was_first_seen() {
        let start = Instant::now();
        let mut pending = PendingSince::default();
        let check = "GitHub check cargo test on PR #889";
        assert_eq!(pending.seen(check, start), Duration::ZERO);
        let later = start + Duration::from_secs(600);
        assert_eq!(pending.seen(check, later), Duration::from_secs(600));
        assert_eq!(
            pending.seen("another", later),
            Duration::ZERO,
            "each its own"
        );
    }

    #[test]
    fn a_check_pending_too_long_fails_naming_it() {
        let stop = pending_too_long(
            "GitHub check cargo test on PR #889",
            Duration::from_secs(20 * 60 + 5),
        );
        let Stop::Fail(failure) = stop else {
            panic!("a failure");
        };
        assert_eq!(failure.kind, FailureKind::Check);
        assert!(
            failure
                .reason
                .starts_with("GitHub check cargo test on PR #889 was still pending after 20 min"),
            "{}",
            failure.reason
        );
    }
}
