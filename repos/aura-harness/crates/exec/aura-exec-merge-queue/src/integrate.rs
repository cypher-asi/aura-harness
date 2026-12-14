//! Landing one entry: merge the latest target into it in the queue's own
//! worktree, run the checks there, then move the target branch to the
//! result, fast-forward only, or merge the branch's PR pinned to the
//! tested head ([`pull_request`]).
//!
//! The queue merges rather than rebases: an agent's `git_ship` already
//! merged the target into its branch and resolved what conflicted, and a
//! rebase would drop that merge and replay the conflict. A branch based
//! on the latest target lands as it is; any other gets one merge commit
//! (the target first, then the branch).
//!
//! ## Invariants
//!
//! - The target branch only ever fast-forwards: the remote push never
//!   forces, and a local target moves with a compare-and-swap
//!   `update-ref` or a `merge --ff-only` of a clean checkout. The one
//!   push that doesn't move it creates it: on a remote with no branch but
//!   agents', the first entry's checked head becomes the target
//!   ([`first`]).
//! - Nothing lands unless every check passed on exactly the commit that
//!   lands. The checks are those of the target's own config file
//!   ([`QueueConfig::with_checks`]), read per entry.
//! - All work happens in the queue's worktree (in its work folder outside
//!   `.git`, see [`RepoPaths`]) and in private `refs/aura-queue/*` refs; agents' workspaces
//!   and the user's checkout are never touched, except that a local
//!   target checked out clean is fast-forwarded like `git pull` would.
//!
//! ## Failure modes
//!
//! A conflict only in generated files (the changelog, lockfiles) is
//! resolved mechanically and the merge goes on to the checks
//! ([`crate::resolve`]). Any other conflict, a failed check, a branch
//! gone from the remote or a force-pushed commit fails the entry with its
//! reason. The runner's or the network's trouble (a git error it
//! recognizes, a target the remote lacks while it has other branches, a
//! check that can't start or link on the plain target either) holds the
//! queue instead ([`trouble`]). A target the remote lacks while it has no
//! branch but agents' is created from the entry ([`first`]).
//! A target that moved while the entry
//! was checked is retried from the fetch, up to [`LAND_ATTEMPTS`] times.

use crate::batch::BatchOutcome;
use crate::config::{Landing, QueueConfig};
use crate::credentials::GitCredentials;
use crate::entry::MergeEntry;
use crate::error::QueueError;
use crate::forge::Forge;
use crate::lease::{Ownership, RemoteLease};
use crate::report::{Failure, FailureKind, Hold};
use crate::stale_locks::LockScope;
use crate::state::RunOutcome;
use crate::tree::{Round, RoundOutcome};
use async_trait::async_trait;
use std::sync::Arc;

pub use crate::repo::RepoPaths;
pub use access::LOGIN_EXPIRED;

pub(crate) mod access;
mod agent_head;
mod batch;
mod checking;
mod diagnose;
mod fetch;
mod first;
mod land;
mod merging;
mod outside;
mod pipeline;
mod pull_request;
mod remote;
mod revision_checks;
mod run;
mod stage;
mod stamp;
mod tree;
mod trouble;
mod worktree;

/// How many times an entry is tried again when the target moved under it.
pub const LAND_ATTEMPTS: u32 = 3;
const TARGET_REF: &str = "refs/aura-queue/target";
const ENTRY_REF: &str = "refs/aura-queue/entry";

/// Lands entries. The queue's processor runs one at a time.
#[async_trait]
pub trait Integrator: Send + Sync {
    /// Try to land `entry`; says how it went.
    async fn integrate(&self, entry: &MergeEntry) -> RunOutcome;

    /// The target's tip when it holds `entry`'s commit, which means the
    /// entry landed; `None` when it doesn't or that can't be told.
    async fn landed(&self, _entry: &MergeEntry) -> Option<String> {
        None
    }

    /// The target's tip now, read from `remote` (else the local branch);
    /// `None` when it can't be read. A held queue polls it to tell when
    /// the target moved.
    async fn target_tip(&self, _remote: Option<&str>) -> Option<String> {
        None
    }

    /// Most entries one batch may hold ([`crate::batch`]); 1, no
    /// batches, unless the integrator lands them.
    async fn batch_limit(&self) -> usize {
        1
    }

    /// Try to land `entries` (two or more, oldest first) as one tested
    /// merge; by default it can't, and they run one at a time.
    async fn integrate_batch(&self, _entries: &[MergeEntry]) -> BatchOutcome {
        BatchOutcome::Single
    }

    /// Most batches checked at once ([`crate::batch`], "Pipelines"); 1
    /// unless the integrator has check workers.
    async fn pipeline_limit(&self) -> usize {
        1
    }

    /// Try to land `entries` (oldest first) as batches of `segment`
    /// checked at once; by default only the first batch is tried.
    async fn integrate_pipeline(&self, entries: &[MergeEntry], segment: usize) -> BatchOutcome {
        self.integrate_batch(entries.get(..segment).unwrap_or(entries))
            .await
    }

    /// Most leaves of a tree ([`crate::tree`]); 1, no tree, unless the
    /// integrator has check workers.
    async fn tree_limit(&self) -> usize {
        1
    }

    /// Run one round of a tree; by default it judges nothing.
    async fn integrate_round(&self, round: &Round) -> RoundOutcome {
        RoundOutcome::untested(round)
    }

    /// Whether this queue may land now, taking or renewing its landing
    /// lease ([`crate::lease`]); always, without one.
    async fn own_landing(&self) -> Ownership {
        Ownership::Owned
    }

    /// The hold to keep while a push would be refused for the queue's
    /// GitHub login ([`LOGIN_EXPIRED`]); `None` when it would work, or
    /// can't be told.
    async fn push_access(&self) -> Option<Hold> {
        None
    }

    /// The feed it reports each run's steps into ([`crate::live`]);
    /// none by default, and the queue's feed then stays quiet.
    fn feed(&self) -> Option<crate::live::Feed> {
        None
    }

    /// Remove the git locks a run cut off by a crash left behind, once no
    /// git works in the repo ([`crate::stale_locks`]); nothing by default.
    async fn clear_stale_locks(&self) {}

    /// What it saw since this was last asked ([`crate::runs::RunFacts`]):
    /// the commits the run merged and tested, and the flaky tests. The
    /// processor asks before a run, which clears them, and after it.
    fn take_facts(&self) -> crate::runs::RunFacts {
        crate::runs::RunFacts::default()
    }

    /// Resolve the repo's target again ([`crate::resolve_target`]) and
    /// follow it; the new target when it changed. One fixed to a target
    /// never changes: `None`, the default.
    async fn refresh_target(&self) -> Option<String> {
        None
    }
}

/// Why landing stopped.
enum Stop {
    Fail(Box<Failure>),
    /// The target or the branch moved since it was fetched: try again.
    Moved,
    /// Not the entry's fault: hold the queue.
    Hold(Box<Hold>),
}

impl Stop {
    fn fail(kind: FailureKind, reason: impl Into<String>) -> Self {
        Self::Fail(Box::new(Failure::new(kind, reason)))
    }
}

impl From<QueueError> for Stop {
    /// A git call GitHub refused for the login holds the queue; so does
    /// the network's or the runner's trouble ([`trouble`]): a git error
    /// it recognizes, a file of the queue's own that can't be written, a
    /// wait that ran out. Any other error fails the entry.
    fn from(error: QueueError) -> Self {
        let said = error.to_string();
        if access::refused_login(&said) {
            return Self::Hold(Box::new(access::login_hold(&said)));
        }
        let trouble = match &error {
            QueueError::Lease(_) => return Self::Hold(Box::new(land::lease_lost())),
            QueueError::Git { command, reason } => trouble::git_trouble(command, reason),
            QueueError::UnverifiedDestination(_)
            | QueueError::Io { .. }
            | QueueError::TimedOut { .. } => Some(trouble::Trouble::Runner),
            _ => None,
        };
        match trouble {
            Some(trouble) => Self::Hold(Box::new(trouble.hold(said))),
            None => Self::fail(FailureKind::Other, said),
        }
    }
}

/// Who a merge commit credits, given the entry's agent code (`RUS207`).
pub type CreditSource =
    Arc<dyn Fn(Option<&str>) -> Option<aura_core_types::commit_credit::CommitCredit> + Send + Sync>;

type Step<T> = Result<T, Stop>;

/// Lands entries with git, as [`QueueConfig`] says.
pub struct GitIntegrator {
    repo: RepoPaths,
    config: QueueConfig,
    /// Where the repo's PRs live; entries land by push without one
    forge: Option<Arc<dyn Forge>>,
    /// Who an entry's merge commit credits, by the entry's agent code
    credit: Option<CreditSource>,
    /// The target's tip after this integrator's last merge: the newest
    /// commit known to pass the checks
    last_green: std::sync::Mutex<Option<String>>,
    /// The broken target this integrator found last: an entry failing
    /// the same tests on the same tip parks without running them again
    known_broken: std::sync::Mutex<Option<Hold>>,
    /// The target tip the failing tests last passed on when run there
    /// again, and those tests: a later failure of them on the same tip
    /// is the merge's without running them there again
    known_green: std::sync::Mutex<Option<(String, Vec<String>)>>,
    /// The lease every push to the remote target is fenced on, when shared
    lease: Option<Arc<RemoteLease>>,
    /// The GitHub login its fetches and pushes use ([`remote`])
    credentials: Option<Arc<dyn GitCredentials>>,
    /// Variables every check runs with (a runner's `CARGO_TARGET_DIR`)
    check_env: Vec<(String, String)>,
    /// Where a cloud runner's checks run confined ([`crate::checks::jail`])
    check_jail: Option<crate::checks::CheckJail>,
    /// The checks a runner's pre-ship checks passed: one that passed on
    /// the merge's very tree and target isn't run again
    passed: Option<Arc<crate::checks::PassedChecks>>,
    /// Variables every git call to the remote runs with ([`remote`])
    git_env: Vec<(String, String)>,
    /// Whether the checks running now test a batch: they get
    /// [`crate::BATCH_ENV`]. One processor runs one check at a time.
    testing_batch: std::sync::atomic::AtomicBool,
    /// Where its runs report their steps ([`crate::live`])
    feed: crate::live::Feed,
    /// Which of the repo's git locks a recovery may clear
    lock_scope: LockScope,
    /// What the run under way saw, for its record ([`Integrator::take_facts`])
    facts: std::sync::Mutex<crate::runs::RunFacts>,
    /// Which entries the forge was asked about, for a PR merged outside
    /// the queue ([`outside`])
    outside: std::sync::Mutex<outside::OutsideMemo>,
}

impl GitIntegrator {
    /// An integrator for `repo` with `config`.
    #[must_use]
    pub fn new(repo: RepoPaths, config: QueueConfig) -> Self {
        Self {
            config,
            forge: None,
            credit: None,
            last_green: std::sync::Mutex::new(None),
            known_broken: std::sync::Mutex::new(None),
            known_green: std::sync::Mutex::new(None),
            lease: None,
            credentials: None,
            check_env: Vec::new(),
            check_jail: None,
            passed: None,
            git_env: Vec::new(),
            testing_batch: std::sync::atomic::AtomicBool::new(false),
            feed: crate::live::Feed::recording(repo.run_logs()),
            lock_scope: LockScope::QueueOwned,
            facts: std::sync::Mutex::default(),
            outside: std::sync::Mutex::default(),
            repo,
        }
    }

    /// This integrator, running every check with `env` set: a runner's
    /// persistent build cache, for one.
    #[must_use]
    pub fn with_check_env(mut self, env: Vec<(String, String)>) -> Self {
        self.check_env = env;
        self
    }

    /// This integrator, running every check in `jail`: a cloud runner's
    /// ([`crate::checks::jail`]).
    #[must_use]
    pub fn with_check_jail(mut self, jail: Option<crate::checks::CheckJail>) -> Self {
        self.check_jail = jail;
        self
    }

    /// This integrator, skipping a check `passed` says already passed on
    /// the merge's tree and target: a runner's, sharing its pre-ship
    /// checks' passes.
    #[must_use]
    pub fn with_passed_checks(mut self, passed: Arc<crate::checks::PassedChecks>) -> Self {
        self.passed = Some(passed);
        self
    }

    /// This integrator, reporting its runs into `feed`: the feed of the
    /// one it replaces, so a queue that follows a new target
    /// ([`crate::TargetFollower`]) keeps showing its runs live.
    #[must_use]
    pub fn with_feed(mut self, feed: crate::live::Feed) -> Self {
        self.feed = feed;
        self
    }

    /// This integrator, landing on a remote only while it holds `lease`.
    #[must_use]
    pub fn with_lease(mut self, lease: Arc<RemoteLease>) -> Self {
        self.lease = Some(lease);
        self
    }

    /// This integrator, owning its clone as a runner does: a recovery may
    /// clear any git lock in it, not only the queue's own.
    #[must_use]
    pub fn owns_clone(mut self) -> Self {
        self.lock_scope = LockScope::WholeClone;
        self
    }

    /// What the run under way saw so far.
    fn facts(&self) -> std::sync::MutexGuard<'_, crate::runs::RunFacts> {
        self.facts
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    /// The newest target commit known to pass the checks.
    fn last_green(&self) -> Option<String> {
        self.last_green
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .clone()
    }

    /// This integrator, landing pushed entries through their PRs on
    /// `forge` ([`Landing`]).
    #[must_use]
    pub fn with_forge(mut self, forge: Arc<dyn Forge>) -> Self {
        self.forge = Some(forge);
        self
    }

    /// Credit each merge commit as `credit` says for the entry's agent
    /// code: its author (the queue stays committer) and co-author
    /// trailers. Without it, merges are the queue's alone.
    #[must_use]
    pub fn with_credit(mut self, credit: CreditSource) -> Self {
        self.credit = Some(credit);
        self
    }

    async fn attempt(&self, entry: &MergeEntry) -> Step<RunOutcome> {
        let Some(target) = self.fetch(entry).await? else {
            return self.attempt_first(entry).await;
        };
        self.prepare_worktree(&target).await?;
        if let Some(forge) = self.forge_for(entry, &target).await? {
            return self.attempt_pr(forge.as_ref(), entry, &target).await;
        }
        let Some((landing, how)) = self.merge(entry, &target).await? else {
            // Landed already, by a run of its own cut off after its push
            // perhaps: that run's merge is what landed it.
            let merged = self.landing_of(&entry.head, &target).await;
            return Ok(RunOutcome::Merged {
                merged: merged.unwrap_or(target),
                note: "already on the target branch; nothing to merge".to_string(),
                pr: None,
            });
        };
        self.feed.say(how.clone(), crate::live::Tone::Plain);
        let checked = self.check(&target).await?;
        let landing_on = format!("landing on {}", self.config.target);
        self.feed.stage(crate::live::Stage::Land, landing_on);
        self.land(entry, &landing, &target).await?;
        Ok(RunOutcome::Merged {
            merged: landing,
            note: format!("{how}; {checked}"),
            pr: None,
        })
    }

    /// The forge `entry` lands through, as the target's config says
    /// ([`Landing`]); `None` to push it to the target.
    async fn forge_for(&self, entry: &MergeEntry, target: &str) -> Step<Option<Arc<dyn Forge>>> {
        let land = self.checks_at(target, &self.repo.worktree()).await?.land;
        let forge = entry.remote.as_ref().and(self.forge.clone());
        match (land, forge) {
            (Landing::Push, _) | (Landing::Auto, None) => Ok(None),
            (_, Some(forge)) => Ok(Some(forge)),
            (Landing::PullRequest, None) => Err(Stop::fail(
                FailureKind::Other,
                "the repo lands through pull requests, but the queue has no GitHub repo for it",
            )),
        }
    }
}

#[async_trait]
impl Integrator for GitIntegrator {
    async fn landed(&self, entry: &MergeEntry) -> Option<String> {
        match entry.remote.as_deref() {
            Some(remote) => self.remote_holds(remote, &entry.head).await,
            None => {
                let branch = format!("refs/heads/{}", self.config.target);
                self.holds(&branch, &entry.head).await
            }
        }
    }

    async fn target_tip(&self, remote: Option<&str>) -> Option<String> {
        self.tip_of_target(remote).await
    }

    async fn batch_limit(&self) -> usize {
        self.configured_batch().await.0
    }

    async fn integrate_batch(&self, entries: &[MergeEntry]) -> BatchOutcome {
        self.land_batch(entries).await
    }

    async fn pipeline_limit(&self) -> usize {
        self.configured_batch().await.1
    }

    async fn integrate_pipeline(&self, entries: &[MergeEntry], segment: usize) -> BatchOutcome {
        self.land_pipeline(entries, segment).await
    }

    async fn tree_limit(&self) -> usize {
        self.configured_batch().await.2
    }

    async fn integrate_round(&self, round: &Round) -> RoundOutcome {
        self.land_round(round).await
    }

    async fn push_access(&self) -> Option<Hold> {
        self.check_push_access().await
    }

    async fn own_landing(&self) -> Ownership {
        match &self.lease {
            Some(lease) => lease.claim().await,
            None => Ownership::Owned,
        }
    }

    async fn integrate(&self, entry: &MergeEntry) -> RunOutcome {
        self.run_reported(entry).await
    }

    fn feed(&self) -> Option<crate::live::Feed> {
        Some(self.feed.clone())
    }

    async fn clear_stale_locks(&self) {
        crate::stale_locks::clear_logged(&self.repo, self.lock_scope).await;
    }

    fn take_facts(&self) -> crate::runs::RunFacts {
        std::mem::take(&mut *self.facts())
    }
}
