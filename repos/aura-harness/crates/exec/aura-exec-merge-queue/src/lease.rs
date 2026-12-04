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
//! - Taking, renewing and the fenced push are serialized in this process
//!   (one async lock), so a renewal never races this queue's own landing.

use crate::credentials::{GitCredentials, Login};
use crate::error::QueueError;
use crate::git;
use chrono::{DateTime, Duration, Utc};
use serde::{Deserialize, Serialize};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use tokio::sync::Mutex;

/// The lease's ref on the remote.
pub const LEASE_REF: &str = "refs/aura-queue/lease";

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
    owner: String,
    times: LeaseTimes,
    git_timeout: std::time::Duration,
    clock: Clock,
    held: Mutex<Option<Held>>,
    /// When set, the lease is taken from no one (or from an expired
    /// owner) only while this is `true`: a hub whose runner lands
    takeover: Option<Arc<AtomicBool>>,
    /// The GitHub login its pushes and reads use ([`crate::credentials`])
    credentials: Option<Arc<dyn GitCredentials>>,
    /// What the last read of the remote found (`lease/seen.rs`)
    seen: std::sync::Mutex<Option<SeenLease>>,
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
            owner: owner.to_string(),
            times,
            git_timeout: crate::config::GIT_TIMEOUT,
            clock: Arc::new(Utc::now),
            held: Mutex::new(None),
            takeover: None,
            credentials: None,
            seen: std::sync::Mutex::new(None),
        }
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
    pub async fn claim(&self) -> Ownership {
        let mut held = self.held.lock().await;
        match self.try_claim(&mut held).await {
            Ok(ownership) => ownership,
            Err(error) => Ownership::Unknown(error.to_string()),
        }
    }

    /// Give the lease up, when this queue holds it: it is dated expired
    /// long ago, so no clock, however wrong, takes it for live.
    ///
    /// # Errors
    /// The remote couldn't be written.
    pub async fn release(&self) -> Result<(), QueueError> {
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

    /// Push `landing` to `branch` (`refs/heads/main`) on the remote,
    /// atomically with a renewal of the lease this queue holds: both, or
    /// neither. The branch is never forced.
    ///
    /// # Errors
    /// Git failed for another reason than a rejection (the push may have
    /// landed all the same when it timed out).
    pub async fn push_fenced(&self, landing: &str, branch: &str) -> Result<Fenced, QueueError> {
        let mut held = self.held.lock().await;
        let now = (self.clock)();
        let expired = held
            .as_ref()
            .is_none_or(|current| current.record.expires_at <= now);
        if expired && self.try_claim(&mut held).await? != Ownership::Owned {
            return Ok(Fenced::NotOwner);
        }
        let Some(current) = held.clone() else {
            return Ok(Fenced::NotOwner);
        };
        let record = LeaseRecord {
            expires_at: now + self.times.ttl,
            ..current.record
        };
        let sha = self.commit(&record).await?;
        let lease = format!("--force-with-lease={LEASE_REF}:{}", current.sha);
        let target_spec = format!("{landing}:{branch}");
        let lease_spec = format!("{sha}:{LEASE_REF}");
        let args = [
            "push",
            "--atomic",
            "--porcelain",
            &lease,
            &self.remote,
            &target_spec,
            &lease_spec,
        ];
        let pushed = self.remote_git(&args).await?;
        let fenced = fenced_outcome(&pushed);
        match fenced {
            Some(Fenced::Pushed) => *held = Some(Held { sha, record }),
            Some(Fenced::NotOwner) => *held = None,
            _ => {}
        }
        fenced.ok_or_else(|| QueueError::Git {
            command: "push".to_string(),
            reason: format!("fenced push to {}: {}", self.remote, pushed.stderr),
        })
    }

    /// The lease on the remote now, if any.
    async fn read(&self) -> Result<Option<Held>, QueueError> {
        let listed = self
            .remote_ok(&["ls-remote", &self.remote, LEASE_REF])
            .await?;
        let Some(sha) = listed.lines().find_map(|line| {
            let (sha, name) = line.split_once('\t')?;
            (name == LEASE_REF).then(|| sha.to_string())
        }) else {
            self.keep_seen(None);
            return Ok(None);
        };
        let spec = format!("+{LEASE_REF}:refs/aura-queue/lease-seen");
        let args = [&git::FETCH_ARGS[..], &[&self.remote, &spec]].concat();
        self.remote_ok(&args).await?;
        let said = git::ok(
            &self.top,
            &["log", "-1", "--format=%ct%n%B", &sha],
            self.git_timeout,
        )
        .await?;
        let record = record_of(&said, &sha, self.times.ttl);
        self.keep_seen(Some(&record));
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
        let lease = format!("--force-with-lease={LEASE_REF}:{expected}");
        let spec = format!("{sha}:{LEASE_REF}");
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

/// How an atomic fenced push went, from its porcelain output; `None`
/// when it failed for another reason.
fn fenced_outcome(pushed: &git::GitOutput) -> Option<Fenced> {
    if pushed.ok {
        return Some(Fenced::Pushed);
    }
    let said = format!("{}\n{}", pushed.stdout, pushed.stderr);
    let lease_line = said
        .lines()
        .find(|line| line.contains(LEASE_REF) && line.starts_with('!'));
    if lease_line.is_some_and(|line| line.contains("stale info")) {
        return Some(Fenced::NotOwner);
    }
    if said.contains("non-fast-forward") || said.contains("fetch first") {
        return Some(Fenced::Moved);
    }
    rejected(pushed).then_some(Fenced::Moved)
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

mod seen;
mod stale;
pub use seen::{SeenLease, SEEN_FRESH};
#[cfg(test)]
mod tests;
