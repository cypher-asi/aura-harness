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
//!
//! A required check that fails on an entry is read on the target's tip
//! too ([`Forge::commit_check`]), as the diagnosis runs a failing test on
//! the plain target (`integrate/diagnose.rs`): failed there as well, the
//! target is red on its own, and the entry waits, parked at that tip,
//! until the target moves ([`HoldKind::TargetBroken`]), rather than being
//! told to fix what it didn't break. A tip that passed it, hasn't
//! finished it, has none so named or can't be read fails the entry, as
//! does any check failing under [`CheckGate::All`].
//!
//! The same read tells whether the target requires the queue's own
//! status ([`STATUS_CONTEXT`], [`OwnStatus`]): GitHub then refuses a push
//! to the target unless its commit carries that status, so the landing
//! stages the tested merge first and its status must be set
//! (`integrate/stage.rs`). After a failed read the merge is staged too,
//! but its status is set as well as it can be ([`OwnStatus::Unknown`]): a
//! token without Commit statuses doesn't hold the queue over a read that
//! failed, and a target that does require it refuses the push instead.

use super::diagnose::BROKEN_RETRY;
use super::pull_request::forge_stop;
use super::{GitIntegrator, Step, Stop};
use crate::entry::short_sha;
use crate::forge::{
    failed_check_name, CheckGate, Forge, ForgeError, RevisionChecks, STATUS_CONTEXT,
};
use crate::live::{Feed, Tone};
use crate::report::{FailureKind, Hold, HoldKind};
use chrono::Utc;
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
    /// A check failed, as the forge names it
    Failed(String),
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
            RevisionChecks::Failed(failed) => Ok(Read::Failed(failed)),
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

/// Whether the target requires the queue's own status
/// ([`STATUS_CONTEXT`]), as the one read of its required checks says.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum OwnStatus {
    /// It requires it: the tested merge is staged on GitHub and its
    /// status set before the target is pushed, or nothing lands
    Required,
    /// Its required checks couldn't be read: the tested merge is staged
    /// and its status set as well as it can be
    Unknown,
    /// It doesn't: the status is set as well as it can be
    BestEffort,
}

/// What the read `required` of the target's required checks says of the
/// queue's own status; a failed read is [`OwnStatus::Unknown`].
fn own_status(required: &Result<BTreeSet<String>, ForgeError>) -> OwnStatus {
    match required {
        Ok(names)
            if !names
                .iter()
                .any(|name| name.eq_ignore_ascii_case(STATUS_CONTEXT)) =>
        {
            OwnStatus::BestEffort
        }
        Ok(_) => OwnStatus::Required,
        Err(_) => OwnStatus::Unknown,
    }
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
    /// Wait for the GitHub checks the target requires on every PR head of
    /// `heads`, the target's tip being `base`; whether the target requires
    /// the queue's own status, told by that same read.
    pub(super) async fn wait_for_checks<'a>(
        &self,
        forge: &dyn Forge,
        base: &str,
        heads: impl IntoIterator<Item = (u64, &'a str)> + Send,
    ) -> Step<OwnStatus> {
        let heads: Vec<_> = heads.into_iter().collect();
        if heads.is_empty() {
            // No PR to wait on (a landing through a forge always has
            // one): nothing was read.
            return Ok(OwnStatus::Unknown);
        }
        let target = &self.config.target;
        self.feed
            .wait_on(format!("a read of the GitHub checks {target} requires"));
        let required = forge.required_checks(target).await;
        let own = own_status(&required);
        let (gate, fallback) = landing_gate(target, required, &self.feed);
        if matches!(&gate, CheckGate::Required(names) if names.is_empty()) {
            return Ok(own);
        }
        self.wait_on_revisions(forge, base, &gate, fallback, heads)
            .await?;
        Ok(own)
    }

    /// Read the checks `gate` counts on every PR head of `heads` until
    /// they all passed, or one fails, stays pending too long, or the
    /// whole wait runs past the check timeout.
    async fn wait_on_revisions(
        &self,
        forge: &dyn Forge,
        base: &str,
        gate: &CheckGate,
        fallback: Option<String>,
        heads: Vec<(u64, &str)>,
    ) -> Step<()> {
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
    /// the limit, or failed ([`Self::check_failed`]).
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
                Read::Failed(failed) => {
                    return Err(self.check_failed(forge, base, revision, &failed).await)
                }
            };
            waits_on.get_or_insert(what);
        }
        Ok(waits_on)
    }

    /// Why the land step stops for the GitHub check `failed` (as the
    /// forge names it) that failed on `revision`: the entry's failure,
    /// unless it is a required check that fails on the target's tip
    /// `base` too, where the target is red on its own and the entry waits
    /// for it to move.
    async fn check_failed(
        &self,
        forge: &dyn Forge,
        base: &str,
        revision: &Revision<'_>,
        failed: &str,
    ) -> Stop {
        let number = revision.number;
        let failure = Stop::fail(
            FailureKind::Check,
            format!(
                "GitHub check {failed} failed on PR #{number} at {}",
                revision.head
            ),
        );
        if !matches!(revision.gate, CheckGate::Required(_)) {
            return failure;
        }
        let name = failed_check_name(failed);
        let target = &self.config.target;
        self.feed
            .wait_on(format!("a read of GitHub check {name} on {target}"));
        match forge.commit_check(base, name).await {
            Ok(RevisionChecks::Failed(there)) => {
                tracing::info!(
                    check = name,
                    tip = base,
                    "A required GitHub check fails on the target too; parking"
                );
                Stop::Hold(Box::new(self.red_on_target(base, name, &there).await))
            }
            Ok(_) => failure,
            Err(error) => {
                tracing::warn!(%error, check = name, "Could not read a GitHub check on the target's tip");
                failure
            }
        }
    }

    /// The hold for a target whose tip `tip` fails the required GitHub
    /// check `name` on its own (`there`, as the forge names it).
    async fn red_on_target(&self, tip: &str, name: &str, there: &str) -> Hold {
        let now = Utc::now();
        let target = &self.config.target;
        Hold {
            reason: format!(
                "{target} at {} fails the required GitHub check {name} on its own ({there}); \
                 the entries that hit it wait until {target} moves",
                short_sha(tip)
            ),
            kind: HoldKind::TargetBroken,
            since: now,
            retry_at: now + BROKEN_RETRY,
            target_tip: Some(tip.to_string()),
            tests: Vec::new(),
            excerpt: None,
            suspects: self.suspects(tip).await,
        }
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

    #[test]
    fn a_failed_check_is_looked_up_on_the_target_by_its_name_alone() {
        let failed = RevisionChecks::failed("CI: cargo test", "timed_out");
        let RevisionChecks::Failed(text) = failed else {
            panic!("a failed read");
        };
        assert_eq!(failed_check_name(&text), "CI: cargo test");
        assert_eq!(failed_check_name("external-lint"), "external-lint");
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

    #[test]
    fn the_queues_own_status_is_required_when_named_and_unknown_when_unreadable() {
        let named = Ok(names(&["cargo test", "Aura/Merge-Queue"]));
        assert_eq!(own_status(&named), OwnStatus::Required, "any case");
        let unread = Err(ForgeError::Unavailable("gh api timed out".into()));
        assert_eq!(own_status(&unread), OwnStatus::Unknown);
        let others = Ok(names(&["cargo test"]));
        assert_eq!(own_status(&others), OwnStatus::BestEffort);
        assert_eq!(own_status(&Ok(BTreeSet::new())), OwnStatus::BestEffort);
    }
}
