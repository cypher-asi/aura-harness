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
//!   `update-ref` or a `merge --ff-only` of a clean checkout.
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
//! ([`crate::resolve`]). Any other conflict, a failed check, a missing
//! branch or commit, or a git error fails the entry with its reason. A target that moved while the entry
//! was checked is retried from the fetch, up to [`LAND_ATTEMPTS`] times.

use crate::batch::BatchOutcome;
use crate::config::{Landing, QueueConfig};
use crate::credentials::GitCredentials;
use crate::entry::{short_sha, MergeEntry};
use crate::error::QueueError;
use crate::forge::Forge;
use crate::git;
use crate::lease::{Ownership, RemoteLease};
use crate::report::{Failure, FailureKind, Hold};
use crate::resolve::{self, conflict_reason, Settled};
use crate::state::RunOutcome;
use async_trait::async_trait;
use std::path::{Path, PathBuf};
use std::sync::Arc;

pub use crate::repo::RepoPaths;
pub use access::LOGIN_EXPIRED;

pub(crate) mod access;
mod batch;
mod checking;
mod diagnose;
mod land;
mod pull_request;
mod remote;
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
    /// A git call GitHub refused for the login holds the queue; any
    /// other error fails the entry.
    fn from(error: QueueError) -> Self {
        let said = error.to_string();
        if access::refused_login(&said) {
            return Self::Hold(Box::new(access::login_hold(&said)));
        }
        Self::fail(FailureKind::Other, said)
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
    /// The lease every push to the remote target is fenced on, when shared
    lease: Option<Arc<RemoteLease>>,
    /// The GitHub login its fetches and pushes use ([`remote`])
    credentials: Option<Arc<dyn GitCredentials>>,
    /// Variables every check runs with (a runner's `CARGO_TARGET_DIR`)
    check_env: Vec<(String, String)>,
    /// Variables every git call to the remote runs with ([`remote`])
    git_env: Vec<(String, String)>,
    /// Whether the checks running now test a batch: they get
    /// [`crate::BATCH_ENV`]. One processor runs one check at a time.
    testing_batch: std::sync::atomic::AtomicBool,
}

impl GitIntegrator {
    /// An integrator for `repo` with `config`.
    #[must_use]
    pub const fn new(repo: RepoPaths, config: QueueConfig) -> Self {
        Self {
            repo,
            config,
            forge: None,
            credit: None,
            last_green: std::sync::Mutex::new(None),
            known_broken: std::sync::Mutex::new(None),
            lease: None,
            credentials: None,
            check_env: Vec::new(),
            git_env: Vec::new(),
            testing_batch: std::sync::atomic::AtomicBool::new(false),
        }
    }

    /// This integrator, running every check with `env` set: a runner's
    /// persistent build cache, for one.
    #[must_use]
    pub fn with_check_env(mut self, env: Vec<(String, String)>) -> Self {
        self.check_env = env;
        self
    }

    /// This integrator, landing on a remote only while it holds `lease`.
    #[must_use]
    pub fn with_lease(mut self, lease: Arc<RemoteLease>) -> Self {
        self.lease = Some(lease);
        self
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
        let target = self.fetch(entry).await?;
        self.prepare_worktree(&target).await?;
        if let Some(forge) = self.forge_for(entry, &target).await? {
            return self.attempt_pr(forge.as_ref(), entry, &target).await;
        }
        let Some((landing, how)) = self.merge(entry, &target).await? else {
            return Ok(RunOutcome::Merged {
                merged: target,
                note: "already on the target branch; nothing to merge".to_string(),
                pr: None,
            });
        };
        let checked = self.check(&target).await?;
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

    /// Fetch the target and the entry's branch; returns the target's tip.
    async fn fetch(&self, entry: &MergeEntry) -> Step<String> {
        let top = &self.repo.top;
        let timeout = self.config.git_timeout;
        let target = &self.config.target;
        let target_ref = if let Some(remote) = entry.remote.as_deref() {
            let target_spec = format!("+refs/heads/{target}:{TARGET_REF}");
            let entry_spec = format!("+refs/heads/{}:{ENTRY_REF}", entry.branch);
            self.remote_ok(&[&git::FETCH_ARGS[..], &[remote, &target_spec, &entry_spec]].concat())
                .await?;
            TARGET_REF.to_string()
        } else {
            format!("refs/heads/{target}")
        };
        let tip = git::run(
            top,
            &["rev-parse", "--verify", "--quiet", &target_ref],
            timeout,
        )
        .await?;
        if !tip.ok {
            return Err(Stop::fail(
                FailureKind::Other,
                format!("the target branch {target} does not exist"),
            ));
        }
        let commit = format!("{}^{{commit}}", entry.head);
        let head = git::run(top, &["rev-parse", "--verify", "--quiet", &commit], timeout).await?;
        if !head.ok {
            return Err(Stop::fail(
                FailureKind::Other,
                format!(
                    "commit {} of {} is gone (was the branch force-pushed?)",
                    entry.short_head(),
                    entry.branch
                ),
            ));
        }
        Ok(tip.stdout)
    }

    /// Merge the entry with `target` in the worktree. Returns the commit
    /// to land and how it got there; `None` when it adds nothing.
    async fn merge(&self, entry: &MergeEntry, target: &str) -> Step<Option<(String, String)>> {
        let worktree = self.repo.worktree();
        let timeout = self.config.git_timeout;
        let landed = git::run(
            &worktree,
            &["merge-base", "--is-ancestor", &entry.head, target],
            timeout,
        )
        .await?;
        if landed.ok {
            return Ok(None);
        }
        let based = git::run(
            &worktree,
            &["merge-base", "--is-ancestor", target, &entry.head],
            timeout,
        )
        .await?;
        if based.ok {
            git::ok(
                &worktree,
                &["checkout", "--detach", "--force", &entry.head],
                timeout,
            )
            .await?;
            return Ok(Some((entry.head.clone(), "fast-forward".to_string())));
        }
        self.merge_commit(entry, target).await.map(Some)
    }

    /// Merge the entry into the worktree, which is at `target`, as one
    /// merge commit. Returns it and how it got there.
    async fn merge_commit(&self, entry: &MergeEntry, target: &str) -> Step<(String, String)> {
        let worktree = self.repo.worktree();
        let timeout = self.config.git_timeout;
        let message = format!(
            "Merge {} ({}) through the merge queue",
            entry.branch, entry.id
        );
        let credit = self
            .credit
            .as_ref()
            .and_then(|credit| credit(entry.origin.agent_name.as_deref()));
        let message = credit
            .as_ref()
            .map_or(message.clone(), |credit| credit.message(&message));
        let author = credit.as_ref().and_then(|credit| credit.author.as_ref());
        let merged = git::run_as(
            &worktree,
            &["merge", "--no-ff", "--no-edit", "-m", &message, &entry.head],
            timeout,
            author,
        )
        .await?;
        let mut how = format!("merged with {}", short_sha(target));
        if !merged.ok {
            let resolved = self.settle(&worktree, target, &merged.stderr).await?;
            how.push_str(&format!("; resolved {} mechanically", resolved.join(", ")));
        }
        crate::moved_roots::after_merge(&worktree, timeout, &mut how).await?;
        let landing = git::ok(&worktree, &["rev-parse", "HEAD"], timeout).await?;
        Ok((landing, how))
    }

    /// Settle the conflicted merge in `worktree` ([`resolve::settle`]):
    /// the generated files it resolved, or the entry fails with the
    /// conflicted files after the merge is aborted.
    async fn settle(&self, worktree: &Path, target: &str, stderr: &str) -> Step<Vec<String>> {
        let timeout = self.config.git_timeout;
        let listed = git::run(
            worktree,
            &["diff", "--name-only", "--diff-filter=U"],
            timeout,
        )
        .await?;
        let conflicted: Vec<String> = listed
            .stdout
            .lines()
            .filter(|line| !line.is_empty())
            .map(str::to_string)
            .collect();
        let settled = resolve::settle(worktree, &conflicted, &self.config).await;
        let (real, generated) = match settled {
            Ok(Settled::Resolved(files)) => return Ok(files),
            Ok(Settled::Conflict { real, generated }) => (real, generated),
            Err(error) => (vec![error.to_string()], Vec::new()),
        };
        git::run(worktree, &["merge", "--abort"], timeout).await?;
        let reason = conflict_reason(&self.config.target, target, &real, &generated, stderr);
        Err(Stop::Fail(Box::new(Failure {
            files: real,
            ..Failure::new(FailureKind::Conflict, reason)
        })))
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
        self.configured_batch().await
    }

    async fn integrate_batch(&self, entries: &[MergeEntry]) -> BatchOutcome {
        self.land_batch(entries).await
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
        // An entry whose branch is gone and whose commit is on the target
        // already (it landed, and a copy of it was queued again) is merged:
        // there is nothing to fetch, test or blame it for. A branch that
        // still exists takes the usual path, which also closes its PR.
        if let Some(tip) = self.landed_and_gone(entry).await {
            return RunOutcome::Merged {
                merged: tip,
                note: format!(
                    "{} is on {} already; nothing to merge",
                    entry.short_head(),
                    self.config.target
                ),
                pr: entry.pr.clone(),
            };
        }
        for _ in 0..LAND_ATTEMPTS {
            match self.attempt(entry).await {
                Ok(outcome) => {
                    if let RunOutcome::Merged { merged, .. } = &outcome {
                        *self
                            .last_green
                            .lock()
                            .unwrap_or_else(std::sync::PoisonError::into_inner) =
                            Some(merged.clone());
                    }
                    return outcome;
                }
                Err(Stop::Fail(failure)) => return RunOutcome::Failed(*failure),
                Err(Stop::Hold(hold)) => return RunOutcome::Held(*hold),
                Err(Stop::Moved) => {
                    tracing::info!(entry = %entry.id, "Target moved while checking; trying again");
                }
            }
        }
        RunOutcome::Failed(Failure::new(
            FailureKind::Other,
            format!(
                "{} or the branch kept moving; tried {LAND_ATTEMPTS} times",
                self.config.target
            ),
        ))
    }
}

/// The worktree `worktree list --porcelain` shows with `branch` checked
/// out, if any.
fn checkout_of(listed: &str, branch: &str) -> Option<PathBuf> {
    let mut path = None;
    for line in listed.lines() {
        if let Some(found) = line.strip_prefix("worktree ") {
            path = Some(PathBuf::from(found));
        } else if line.strip_prefix("branch ") == Some(branch) {
            return path;
        }
    }
    None
}

#[cfg(test)]
mod tests;
