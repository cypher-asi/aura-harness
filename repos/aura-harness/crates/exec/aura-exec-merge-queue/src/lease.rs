//! The landing lease: which one of several queues of a repo (the cloud
//! runner's, a hub's) may move the target. See
//! `docs/merge-queue-runner.md` §5.
//!
//! The lease is a ref on the repo's remote, [`LEASE_REF`], pointing at a
//! commit with an empty tree whose message is a [`LeaseRecord`]: owner,
//! epoch and expiry, nothing else.
//!
//! ## Invariants
//!
//! - Every change to the lease is a compare-and-swap on the remote
//!   (`--force-with-lease=<LEASE_REF>:<sha read>`), so two queues can
//!   never both take it.
//! - Every push that moves the target also renews the lease, in one
//!   atomic push fenced on the lease this queue holds
//!   ([`RemoteLease::push_fenced`]). A queue that lost the lease can't
//!   move the target, whatever its clock says. The target itself is never
//!   forced: only the lease ref is.
//! - Clocks decide only when an expired lease may be taken over (after
//!   [`LeaseTimes::skew`] more); never whether a push lands.
//! - Nothing holds the lease for good: a holder that stops renewing it
//!   loses it at expiry plus the skew, to any queue that may take leases,
//!   and a lease commit that says no record expires [`LeaseTimes::ttl`]
//!   after its commit ([`UNREADABLE_OWNER`]). A queue that may not take
//!   the lease lets go of its own owner's live one it doesn't hold, an
//!   earlier run's, at once (`lease/stale.rs`).
//! - Taking and renewing the lease are serialized in this process (one
//!   async lock, `held`), and the fenced push takes that lock only to
//!   prepare and to record how it went, never while git talks to the
//!   remote (`lease/fenced.rs`). A renewal made while a landing push is
//!   under way answers from what this queue holds, at once: it never
//!   waits on a push (q824, q844), and never swaps the lease under the
//!   push's compare-and-swap. The remote's compare-and-swap, not the
//!   lock, keeps a queue that lost the lease from landing.

use crate::credentials::{GitCredentials, Login};
use crate::error::QueueError;
use crate::git;
use chrono::{DateTime, Duration, Utc};
use serde::{Deserialize, Serialize};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use tokio::sync::Mutex;

/// The lease's ref on the remote: the target's, held by the merge leader.
pub const LEASE_REF: &str = "refs/aura-queue/lease";
/// Where each lane's lease lives on the remote, one ref per lane. Not
/// under [`LEASE_REF`]: a ref can't be both a ref and a folder of refs.
pub const LANE_LEASES: &str = "refs/aura-queue/leases";

/// The ref of lane `lane`'s lease, held by the merge runner that owns it.
#[must_use]
pub fn lane_lease_ref(lane: &str) -> String {
    format!("{LANE_LEASES}/{lane}")
}

/// What a lease commit's message says.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LeaseRecord {
    /// Who holds it (`runner:<machine>`, `hub:<host>`)
    pub owner: String,
    /// One more every time it changes hands
    pub epoch: u64,
    /// Until when, unless renewed
    pub expires_at: DateTime<Utc>,
}

/// How long a lease lasts, and the margin before an expired one of
/// another owner may be taken.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LeaseTimes {
    /// How long a lease lasts from its last renewal
    pub ttl: Duration,
    /// How much longer an expired lease is left to its owner, for clocks
    /// that disagree
    pub skew: Duration,
}

impl Default for LeaseTimes {
    fn default() -> Self {
        Self {
            ttl: Duration::minutes(10),
            skew: Duration::minutes(2),
        }
    }
}

/// Who may land now, as [`RemoteLease::claim`] found it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Ownership {
    /// This queue holds the lease
    Owned,
    /// Another queue does, until `until` (plus the skew margin)
    HeldBy {
        /// Its owner
        owner: String,
        /// When it expires unless renewed
        until: DateTime<Utc>,
    },
    /// The remote couldn't be read or written, and why
    Unknown(String),
    /// Nobody holds it, or its holder's expired, but this queue takes it
    /// only when its gate is open ([`RemoteLease::with_takeover_gate`])
    Standby,
}

/// How a fenced push went.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Fenced {
    /// The target moved to the landing and the lease was renewed
    Pushed,
    /// The target moved since it was fetched: try again from the fetch
    Moved,
    /// This queue doesn't hold the lease (any more): it lands nothing
    NotOwner,
}

/// The clock leases are dated by.
pub type Clock = Arc<dyn Fn() -> DateTime<Utc> + Send + Sync>;

#[derive(Debug, Clone)]
struct Held {
    sha: String,
    record: LeaseRecord,
}

/// The lease on one repo's remote, as one queue holds it.
pub struct RemoteLease {
    top: PathBuf,
    remote: String,
    /// The ref it is on: [`LEASE_REF`], or a lane's ([`lane_lease_ref`])
    lease_ref: String,
    owner: String,
    times: LeaseTimes,
    git_timeout: std::time::Duration,
    clock: Clock,
    /// The lease as this queue last took or renewed it. Locked only for
    /// cache reads and writes and the claim's own swaps, never across a
    /// landing push ([`Self::push_fenced`])
    held: Mutex<Option<Held>>,
    /// Held while a landing push is under way. Awaited before `held`,
    /// never after it; a claim only tries it, so it never waits for a push
    pushing: Mutex<()>,
    /// When set, the lease is taken from no one (or from an expired
    /// owner) only while this is `true`: a hub whose runner lands
    takeover: Option<Arc<AtomicBool>>,
    /// The GitHub login its pushes and reads use ([`crate::credentials`])
    credentials: Option<Arc<dyn GitCredentials>>,
}

impl std::fmt::Debug for RemoteLease {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("RemoteLease")
            .field("remote", &self.remote)
            .field("owner", &self.owner)
            .finish_non_exhaustive()
    }
}

impl RemoteLease {
    /// The lease on `remote` of the repo whose top is `top`, held as
    /// `owner`, dated by the system clock.
    #[must_use]
    pub fn new(top: PathBuf, remote: &str, owner: &str, times: LeaseTimes) -> Self {
        Self {
            top,
            remote: remote.to_string(),
            lease_ref: LEASE_REF.to_string(),
            owner: owner.to_string(),
            times,
            git_timeout: crate::config::GIT_TIMEOUT,
            clock: Arc::new(Utc::now),
            held: Mutex::new(None),
            pushing: Mutex::new(()),
            takeover: None,
            credentials: None,
        }
    }

    /// This lease on `lease_ref` instead of the target's: a lane's
    /// ([`lane_lease_ref`]), which fences the pushes to that lane alone.
    #[must_use]
    pub fn on_ref(mut self, lease_ref: &str) -> Self {
        self.lease_ref = lease_ref.to_string();
        self
    }

    /// The ref the lease is on.
    #[must_use]
    pub fn lease_ref(&self) -> &str {
        &self.lease_ref
    }

    /// This lease, read and moved with `credentials` (the token the
    /// queue's `gh` uses) instead of git's own credential helpers.
    #[must_use]
    pub fn with_git_credentials(mut self, credentials: Arc<dyn GitCredentials>) -> Self {
        self.credentials = Some(credentials);
        self
    }

    /// `git <args>` against the remote, with the login when there is one.
    async fn remote_git(&self, args: &[&str]) -> Result<git::GitOutput, QueueError> {
        let login = Login::of(self.credentials.as_deref()).await;
        let options = git::Options {
            login: login.as_ref(),
            ..git::Options::default()
        };
        git::run_with(&self.top, args, self.git_timeout, options).await
    }

    /// [`Self::remote_git`], failing on a non-zero exit.
    async fn remote_ok(&self, args: &[&str]) -> Result<String, QueueError> {
        let login = Login::of(self.credentials.as_deref()).await;
        let options = git::Options {
            login: login.as_ref(),
            ..git::Options::default()
        };
        git::ok_with(&self.top, args, self.git_timeout, options).await
    }

    /// This lease, dated by `clock` instead.
    #[must_use]
    pub fn with_clock(mut self, clock: Clock) -> Self {
        self.clock = clock;
        self
    }

    /// This lease, taken (rather than renewed) only while `gate` is open.
    /// A hub whose runner lands keeps it shut, and opens it when the
    /// runner can't be reached (`docs/merge-queue-runner.md` §6).
    #[must_use]
    pub fn with_takeover_gate(mut self, gate: Arc<AtomicBool>) -> Self {
        self.takeover = Some(gate);
        self
    }

    fn may_take(&self) -> bool {
        self.takeover
            .as_ref()
            .is_none_or(|gate| gate.load(Ordering::SeqCst))
    }

    /// Whether this queue holds the lease, as far as it knows.
    pub async fn holds(&self) -> bool {
        self.held.lock().await.is_some()
    }

    /// Who this queue holds the lease as.
    #[must_use]
    pub fn owner(&self) -> &str {
        &self.owner
    }

    /// Take the lease, or renew it when this queue holds it. Taken from
    /// another owner only once it expired, plus the skew margin.
    ///
    /// While this queue's landing push is under way it answers at once,
    /// from what this queue holds, without touching the remote: that push
    /// renews the lease itself, and a swap now would make the push's
    /// compare-and-swap fail.
    pub async fn claim(&self) -> Ownership {
        let mut held = self.held.lock().await;
        let Ok(_no_push) = self.pushing.try_lock() else {
            return self.while_pushing(held.as_ref());
        };
        match self.try_claim(&mut held).await {
            Ok(ownership) => ownership,
            Err(error) => Ownership::Unknown(error.to_string()),
        }
    }

    /// Who lands, as far as this queue knows, while its push is under way.
    fn while_pushing(&self, held: Option<&Held>) -> Ownership {
        let now = (self.clock)();
        match held {
            Some(current) if now < current.record.expires_at => Ownership::Owned,
            _ => Ownership::Unknown("a landing push is under way".to_string()),
        }
    }

    /// Give the lease up, when this queue holds it: it is dated expired
    /// long ago, so no clock, however wrong, takes it for live. Waits
    /// for a landing push under way to end first.
    ///
    /// # Errors
    /// The remote couldn't be written.
    pub async fn release(&self) -> Result<(), QueueError> {
        let _pushing = self.pushing.lock().await;
        let mut held = self.held.lock().await;
        let Some(current) = held.take() else {
            return Ok(());
        };
        let record = LeaseRecord {
            expires_at: DateTime::<Utc>::UNIX_EPOCH,
            ..current.record
        };
        let sha = self.commit(&record).await?;
        self.swap(&current.sha, &sha).await.map(|_| ())
    }

    async fn try_claim(&self, held: &mut Option<Held>) -> Result<Ownership, QueueError> {
        let now = (self.clock)();
        let current = self.read().await?;
        let holding = matches!(
            (held.as_ref(), current.as_ref()),
            (Some(mine), Some(found)) if mine.sha == found.sha
        );
        let epoch = match self.next_epoch(current.as_ref(), holding, now) {
            Ok(epoch) => epoch,
            Err(ownership) => {
                *held = None;
                if ownership == Ownership::Standby {
                    self.let_go_of_earlier_run(current.as_ref(), now).await;
                }
                return Ok(ownership);
            }
        };
        let record = LeaseRecord {
            owner: self.owner.clone(),
            epoch,
            expires_at: now + self.times.ttl,
        };
        let sha = self.commit(&record).await?;
        let expected = current.as_ref().map_or("", |found| found.sha.as_str());
        if self.swap(expected, &sha).await? {
            if current.is_some_and(|found| found.record.owner != self.owner) {
                tracing::info!(owner = %self.owner, epoch, "Took the merge queue's landing lease");
            }
            *held = Some(Held { sha, record });
            return Ok(Ownership::Owned);
        }
        // Someone changed it between the read and the swap.
        *held = None;
        Ok(match self.read().await? {
            Some(found) => Ownership::HeldBy {
                owner: found.record.owner,
                until: found.record.expires_at,
            },
            None => Ownership::Unknown("the lease changed while it was taken".to_string()),
        })
    }

    /// The epoch this queue would hold the lease `current` at, at `now`;
    /// or why it may not take it. `holding`: this queue took `current`
    /// itself, in this process.
    fn next_epoch(
        &self,
        current: Option<&Held>,
        holding: bool,
        now: DateTime<Utc>,
    ) -> Result<u64, Ownership> {
        let live = |found: &Held| now < found.record.expires_at + self.times.skew;
        let own = |found: &Held| found.record.owner == self.owner;
        let held_by = |found: &Held| Ownership::HeldBy {
            owner: found.record.owner.clone(),
            until: found.record.expires_at,
        };
        match current {
            // Its own lease: renewed while this queue holds it and it is
            // live, or taken back while this queue may take leases (a
            // runner after a restart). A hub whose gate is shut lets go of
            // the lease an earlier run of it held (`stale.rs`): its runner
            // lands.
            Some(found)
                if own(found)
                    && (self.may_take() || (holding && now < found.record.expires_at)) =>
            {
                Ok(found.record.epoch)
            }
            Some(found) if !own(found) && live(found) => Err(held_by(found)),
            _ if !self.may_take() => Err(Ownership::Standby),
            None => Ok(1),
            Some(found) => Ok(found.record.epoch + 1),
        }
    }

    /// The lease on the remote now, if any.
    async fn read(&self) -> Result<Option<Held>, QueueError> {
        let lease_ref = self.lease_ref.as_str();
        let listed = self
            .remote_ok(&["ls-remote", &self.remote, lease_ref])
            .await?;
        let Some(sha) = listed.lines().find_map(|line| {
            let (sha, name) = line.split_once('\t')?;
            (name == lease_ref).then(|| sha.to_string())
        }) else {
            return Ok(None);
        };
        let spec = format!("+{lease_ref}:{lease_ref}-seen");
        let args = [&git::FETCH_ARGS[..], &[&self.remote, &spec]].concat();
        self.remote_ok(&args).await?;
        let said = git::ok(
            &self.top,
            &["log", "-1", "--format=%ct%n%B", &sha],
            self.git_timeout,
        )
        .await?;
        let record = record_of(&said, &sha, self.times.ttl);
        Ok(Some(Held { sha, record }))
    }

    /// A lease commit saying `record`.
    async fn commit(&self, record: &LeaseRecord) -> Result<String, QueueError> {
        let message = serde_json::to_string(record)
            .map_err(|e| QueueError::Corrupt(format!("encoding the lease: {e}")))?;
        let empty = git::ok(&self.top, &["mktree"], self.git_timeout).await?;
        git::ok(
            &self.top,
            &["commit-tree", &empty, "-m", &message],
            self.git_timeout,
        )
        .await
    }

    /// Move the remote's lease from `expected` (`""`: none yet) to `sha`;
    /// `false` when it was no longer `expected`.
    async fn swap(&self, expected: &str, sha: &str) -> Result<bool, QueueError> {
        let lease_ref = &self.lease_ref;
        let lease = format!("--force-with-lease={lease_ref}:{expected}");
        let spec = format!("{sha}:{lease_ref}");
        let args = ["push", "--porcelain", &lease, &self.remote, &spec];
        let pushed = self.remote_git(&args).await?;
        if pushed.ok {
            return Ok(true);
        }
        if rejected(&pushed) {
            return Ok(false);
        }
        Err(QueueError::Git {
            command: "push".to_string(),
            reason: format!("the lease on {}: {}", self.remote, pushed.stderr),
        })
    }
}

/// Whether a push was turned down by the remote (a ref moved), rather
/// than failing.
fn rejected(pushed: &git::GitOutput) -> bool {
    let said = format!("{}\n{}", pushed.stdout, pushed.stderr);
    said.contains("[rejected]") || said.contains("stale info") || said.contains("fetch first")
}

/// Who holds a lease whose commit says no [`LeaseRecord`].
pub const UNREADABLE_OWNER: &str = "unreadable";

/// The record of lease commit `sha`, from `said`: its committer time
/// (unix seconds) on the first line, its message after. A message that
/// is no record (written by hand, or by a future version) is held by
/// [`UNREADABLE_OWNER`] at epoch 0 until `ttl` after its commit, so any
/// queue may take it over once that passed, plus the skew, as an expired
/// lease of anyone: an unreadable lease never holds the landing for good.
fn record_of(said: &str, sha: &str, ttl: Duration) -> LeaseRecord {
    let (time, message) = said.split_once('\n').unwrap_or((said, ""));
    match serde_json::from_str(message.trim()) {
        Ok(record) => record,
        Err(error) => {
            let committed = time
                .trim()
                .parse::<i64>()
                .ok()
                .and_then(|secs| DateTime::from_timestamp(secs, 0))
                .unwrap_or(DateTime::<Utc>::UNIX_EPOCH);
            tracing::warn!(%sha, %error, "The landing lease is not a lease record; it expires as one written when its commit was");
            LeaseRecord {
                owner: UNREADABLE_OWNER.to_string(),
                epoch: 0,
                expires_at: committed + ttl,
            }
        }
    }
}

mod fenced;
mod peek;
mod stale;
#[cfg(test)]
mod tests;

pub use peek::LeaseSeen;
