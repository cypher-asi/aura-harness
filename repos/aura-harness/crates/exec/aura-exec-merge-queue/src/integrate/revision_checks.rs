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
//!
//! Only the checks the target's protection and rulesets require gate a
//! landing ([`landing_gate`]): the queue builds and tests the merge
//! itself and pushes that commit, which GitHub's CI never runs on, so
//! waiting on more is a policy, set on GitHub by marking a check
//! required. None required: the land step waits for none. A failed read
//! of them: it waits for every check, and its status says why.

use super::pull_request::forge_stop;
use super::{GitIntegrator, Step, Stop};
use crate::forge::{CheckGate, Forge, ForgeError, RevisionChecks, STATUS_CONTEXT};
use crate::live::{Feed, Tone};
use crate::report::FailureKind;
use std::collections::{BTreeSet, HashMap};
use std::time::Duration;
use tokio::time::{sleep, timeout, Instant};

struct Revision<'a> {
    gate: &'a CheckGate,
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
            .revision_checks(self.number, self.head, base, self.gate)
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

/// Which checks a landing on `target` waits for, from what the forge read
/// of its required checks, said in `feed`. The queue's own status never
/// counts: it sets it itself, after this wait.
fn landing_gate(
    target: &str,
    required: Result<BTreeSet<String>, ForgeError>,
    feed: &Feed,
) -> (CheckGate, Option<String>) {
    match required {
        Ok(mut names) => {
            names.retain(|name| !name.eq_ignore_ascii_case(STATUS_CONTEXT));
            let said = if names.is_empty() {
                format!("{target} requires no GitHub check; landing waits for none")
            } else {
                let listed = names.iter().cloned().collect::<Vec<_>>().join(", ");
                format!("landing waits for the GitHub checks {target} requires: {listed}")
            };
            feed.say(said, Tone::Plain);
            (CheckGate::Required(names), None)
        }
        Err(error) => {
            tracing::warn!(%error, target, "Could not read the required GitHub checks");
            let note = format!("every check: {target}'s required checks could not be read");
            feed.say(format!("{note} ({error})"), Tone::Bad);
            feed.wait_on(note.clone());
            (CheckGate::All, Some(note))
        }
    }
}

impl GitIntegrator {
    pub(super) async fn wait_for_checks<'a>(
        &self,
        forge: &dyn Forge,
        base: &str,
        heads: impl IntoIterator<Item = (u64, &'a str)> + Send,
    ) -> Step<()> {
        let heads: Vec<_> = heads.into_iter().collect();
        if heads.is_empty() {
            return Ok(());
        }
        let target = &self.config.target;
        self.feed
            .wait_on(format!("a read of the GitHub checks {target} requires"));
        let required = forge.required_checks(target).await;
        let (gate, fallback) = landing_gate(target, required, &self.feed);
        if matches!(&gate, CheckGate::Required(names) if names.is_empty()) {
            return Ok(());
        }
        let gate = &gate;
        let mut revisions: Vec<_> = heads
            .into_iter()
            .map(|(number, head)| Revision {
                gate,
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
                    Some(what) => self.feed.wait_on(match &fallback {
                        Some(note) => format!("{what} ({note})"),
                        None => what,
                    }),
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

    fn names(names: &[&str]) -> BTreeSet<String> {
        names.iter().map(ToString::to_string).collect()
    }

    #[test]
    fn the_required_checks_gate_landing_but_never_the_queues_own() {
        let feed = Feed::new();
        let read = Ok(names(&["cargo test", "Aura/Merge-Queue"]));
        let (gate, fallback) = landing_gate("main", read, &feed);
        assert_eq!(gate, CheckGate::Required(names(&["cargo test"])));
        assert_eq!(fallback, None);
        assert_eq!(feed.waiting(), None);
    }

    #[test]
    fn no_required_check_gates_nothing() {
        let feed = Feed::new();
        let read = Ok(names(&[STATUS_CONTEXT]));
        let (gate, fallback) = landing_gate("main", read, &feed);
        assert_eq!(gate, CheckGate::Required(BTreeSet::new()));
        assert_eq!(fallback, None);
    }

    /// A failed read never reads as "nothing required": the land step
    /// waits for every check, and its status says why.
    #[test]
    fn a_failed_read_of_the_required_checks_waits_for_every_check() {
        let feed = Feed::new();
        let read = Err(ForgeError::Unavailable("gh api timed out".into()));
        let (gate, fallback) = landing_gate("main", read, &feed);
        assert_eq!(gate, CheckGate::All);
        let note = "every check: main's required checks could not be read";
        assert_eq!(fallback.as_deref(), Some(note));
        assert_eq!(feed.waiting().map(|w| w.what).as_deref(), Some(note));
    }
}
