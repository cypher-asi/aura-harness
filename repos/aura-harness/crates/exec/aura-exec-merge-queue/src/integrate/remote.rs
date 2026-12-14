//! The integrator's git calls to the remote: fetches, `ls-remote`s and
//! pushes, signed in with the queue's GitHub login when it has one
//! ([`crate::credentials`]), else with git's own configuration.

use super::GitIntegrator;
use crate::credentials::{GitCredentials, Login};
use crate::entry::MergeEntry;
use crate::error::QueueError;
use crate::git::{self, GitOutput, Options};
use std::sync::Arc;

impl GitIntegrator {
    /// This integrator, signing its fetches and pushes in with
    /// `credentials` (the token its `gh` uses) instead of whatever
    /// credential helper git finds.
    #[must_use]
    pub fn with_git_credentials(mut self, credentials: Arc<dyn GitCredentials>) -> Self {
        self.credentials = Some(credentials);
        self
    }

    /// This integrator, running every git call to the remote with `env`
    /// set over the queue's own variables. Tests give git a home and
    /// config of their own with it, so the machine's credential helpers,
    /// `.netrc` and config in the environment can't answer a login.
    #[doc(hidden)]
    #[must_use]
    pub fn with_git_env(mut self, env: Vec<(String, String)>) -> Self {
        self.git_env = env;
        self
    }

    /// Whether this integrator lands on GitHub: it has a forge or a login.
    pub(super) fn lands_on_github(&self) -> bool {
        self.forge.is_some() || self.credentials.is_some()
    }

    /// The login the next remote call uses, if any.
    async fn login(&self) -> Option<Login> {
        Login::of(self.credentials.as_deref()).await
    }

    /// `git <args>` in the repo's top, against the remote: whatever its
    /// exit status ([`git::run`]).
    pub(super) async fn remote_git(&self, args: &[&str]) -> Result<GitOutput, QueueError> {
        let login = self.login().await;
        let options = Options {
            author: None,
            login: login.as_ref(),
            env: &self.git_env,
        };
        git::run_with(&self.repo.top, args, self.config.git_timeout, options).await
    }

    /// Verify the actual entry remote before pushing a PR branch or landing.
    pub(super) async fn checked_push(
        &self,
        remote: &str,
        spec: &str,
        branch_guard: Option<&str>,
    ) -> Result<GitOutput, QueueError> {
        let _destination = match &self.lease {
            Some(lease) if lease.transfer_epoch().is_some() => {
                return lease
                    .push_with_renewal(remote, spec, branch_guard)
                    .await?
                    .ok_or_else(|| QueueError::Lease("lost the transferred lease".into()));
            }
            Some(lease) => lease.verify_push(remote).await?,
            None => None,
        };
        let mut args = vec!["push", "--porcelain"];
        args.extend(branch_guard);
        args.extend([remote, spec]);
        self.remote_git(&args).await
    }

    /// [`Self::remote_git`], failing on a non-zero exit ([`git::ok`]).
    pub(super) async fn remote_ok(&self, args: &[&str]) -> Result<String, QueueError> {
        let login = self.login().await;
        let options = Options {
            author: None,
            login: login.as_ref(),
            env: &self.git_env,
        };
        git::ok_with(&self.repo.top, args, self.config.git_timeout, options).await
    }

    /// How `entry` landed already, when its branch is gone from its
    /// remote: its commit is on the target, or GitHub says its PR was
    /// merged another way (a squash, a rebase). `None` when the branch is
    /// there, or nothing says it landed.
    pub(super) async fn landed_and_gone(&self, entry: &MergeEntry) -> Option<Gone> {
        let remote = entry.remote.as_deref()?;
        let branch = format!("refs/heads/{}", entry.branch);
        let listed = self.remote_ok(&["ls-remote", remote, &branch]).await.ok()?;
        if !listed.trim().is_empty() {
            return None;
        }
        if let Some(tip) = crate::Integrator::landed(self, entry).await {
            return Some(Gone::OnTarget(tip));
        }
        let forge = self.forge.as_deref();
        let pr = self.merged_at(forge, entry, &entry.head).await.ok()??;
        let target = self.tip_of_target(Some(remote)).await.unwrap_or_default();
        Some(Gone::Merged(super::outside::merged_outside(&pr, &target)))
    }
}

/// How an entry whose branch is gone landed.
pub(super) enum Gone {
    /// Its commit is on the target, whose tip this is
    OnTarget(String),
    /// Its PR was merged on the forge: how the entry ends
    Merged(crate::state::RunOutcome),
}
