//! A renamed GitHub repository, refreshed once for a project's cloud
//! machines and its merge queue runner (`refresh_project_repository`).
//!
//! The rename is verified against the repository's immutable GitHub id
//! ([`crate::repos::RepoSync::refresh`]); only then is the new name given
//! to the clones already out there, by `git remote set-url origin`.
//!
//! ## Invariants
//!
//! - Nothing is renamed but the URL: the project folder, each placement's
//!   repository key, the runner machine, its queue file and the boxd secret
//!   all keep the original name, so queued entries and unpushed commits stay
//!   where they are. No ref, index or working file is touched.
//! - A clone is updated only when its origin is the plain https URL Aura
//!   provisioned, at a name known for the pinned id, with no push URL or
//!   URL rewrite that would send writes elsewhere. Anything else is left
//!   alone and the refresh reports it.
//! - Updates take the clone's exclusive `aura-repository.lock`, the lock the
//!   queue's and the checkpoint's writes hold while they check and use the
//!   destination, so no write goes to a name the refresh replaced.
//! - Only machines of the operator signed in here are touched; a project
//!   with another operator's placements is refused whole.
//! - Delivery is idempotent: a refresh that failed part way is retried with
//!   the same name, and clones at any earlier verified name still match.

use std::collections::BTreeSet;
use std::time::Duration;

use aura_core_types::AgentId;

use super::CloudHub;
use crate::error::{CloudError, CloudResult};
use crate::github::RepoRef;
use crate::machine_env::WORKSPACE_DIR;
use crate::names::{self, repo_tag, LABEL_INSTALL, LABEL_ROLE};
use crate::queue_runner::{runner_spec, LABEL_REPO, ROLE_QUEUE_RUNNER};
use crate::repos::RepoBinding;

/// Longest one machine's update may take.
const DELIVERY_TIMEOUT: Duration = Duration::from_secs(90);

fn refused(message: &str) -> CloudError {
    CloudError::InvalidResponse {
        op: "refresh repository",
        message: message.into(),
    }
}

impl CloudHub {
    /// Refresh the repository of placed `agent` to `candidate`: the agent
    /// tool's entry point. The repository is the one the agent was placed
    /// with, never one it names. `claimed_id` is checked against what
    /// GitHub reports, never trusted alone.
    ///
    /// # Errors
    /// As [`Self::refresh_project_repository`], and when `agent` is not
    /// placed by the operator here or has no GitHub repository.
    pub async fn refresh_repository(
        &self,
        agent: AgentId,
        candidate: &RepoRef,
        claimed_id: Option<u64>,
    ) -> CloudResult<RepoBinding> {
        let hex = agent.to_hex();
        if !self.placed_by_current_user(&hex) {
            return Err(refused("not this operator's placement"));
        }
        let original = self
            .placements
            .lock()
            .agents
            .get(&hex)
            .and_then(|p| p.repo.clone())
            .ok_or_else(|| refused("no GitHub repository on this placement"))?;
        self.refresh_project_repository(&original, candidate, claimed_id)
            .await
    }

    /// The verified binding of the project whose origin is `original`.
    ///
    /// # Errors
    /// A persisted binding could not be read.
    pub async fn project_repository_binding(
        &self,
        original: &RepoRef,
    ) -> CloudResult<Option<RepoBinding>> {
        self.repo_sync().binding(original).await
    }

    /// Verify `candidate` as the repository `original` names now and give
    /// it to every clone of it: the Info → Project edit's entry point, and
    /// the agent tool's. `original` comes from trusted state (the project
    /// folder's origin, a placement), never from the edit. A repository
    /// with no pinned id gets the one GitHub reports for it
    /// ([`crate::repos::RepoSync::refresh`]); `claimed_id` must equal it.
    ///
    /// # Errors
    /// An id GitHub doesn't confirm, a candidate GitHub knows under another id, another
    /// operator's machines on the project, or a clone that could not be
    /// updated. The binding is saved before delivery, so a retry with the
    /// same name finishes it.
    pub async fn refresh_project_repository(
        &self,
        original: &RepoRef,
        candidate: &RepoRef,
        claimed_id: Option<u64>,
    ) -> CloudResult<RepoBinding> {
        if self.grant_backed() {
            return Err(refused("a cloud hub cannot retarget a managed placement"));
        }
        let _one = self.repository_refresh.lock().await;
        let machines = self.machines_of_repo(original)?;
        let binding = self
            .repo_sync()
            .refresh(original, candidate, claimed_id)
            .await?;
        for (machine, dir) in self.runner_clones(original).await? {
            self.deliver_name(&machine, &dir, original, &binding)
                .await?;
        }
        for machine in machines {
            self.deliver_name(&machine, WORKSPACE_DIR, original, &binding)
                .await?;
        }
        tracing::info!(%original, canonical = %binding.canonical, id = binding.id, "Refreshed the repository's name");
        Ok(binding)
    }

    /// The machines of placements on `original`, all the current
    /// operator's.
    fn machines_of_repo(&self, original: &RepoRef) -> CloudResult<BTreeSet<String>> {
        let current = self.current_owner();
        let placements = self.placements.lock();
        let mut machines = BTreeSet::new();
        for placed in placements.agents.values() {
            if placed.repo.as_ref() != Some(original) {
                continue;
            }
            let ours = names::one_operator(
                &current,
                &names::owner_tag(&placed.owner()),
                &names::owner_tag(&current),
            );
            if !ours {
                return Err(refused(
                    "another operator's agents work in this repository; they must refresh it",
                ));
            }
            machines.insert(placed.machine.clone());
        }
        Ok(machines)
    }

    /// The runner machines of `original` in this install, with their clone.
    async fn runner_clones(&self, original: &RepoRef) -> CloudResult<Vec<(String, String)>> {
        let install = self.placements.lock().install.clone();
        let selector = [
            format!("{LABEL_INSTALL}={install}"),
            format!("{LABEL_ROLE}={ROLE_QUEUE_RUNNER}"),
            format!("{LABEL_REPO}={}", repo_tag(&original.full_name())),
        ];
        let runners = self.fleet.provider().list(&selector).await?;
        Ok(runners
            .into_iter()
            .map(|runner| {
                let spec = runner_spec(&runner.name, &original.full_name());
                (runner.name, spec.repo.display().to_string())
            })
            .collect())
    }

    /// Give `binding`'s name to the clone at `dir` on `machine`.
    pub(super) async fn deliver_name(
        &self,
        machine: &str,
        dir: &str,
        original: &RepoRef,
        binding: &RepoBinding,
    ) -> CloudResult<()> {
        let command = refresh_script(dir, &binding.known_names(original), &binding.canonical)?;
        let out = self
            .fleet
            .provider()
            .exec(machine, &command, None, DELIVERY_TIMEOUT)
            .await?;
        if out.success() {
            return Ok(());
        }
        Err(CloudError::ExecFailed {
            machine: machine.into(),
            command: "refresh the verified repository name".into(),
            exit_code: out.exit_code,
            stderr: "the clone is missing, or its origin points somewhere unexpected; \
                     nothing was changed, retry once it is checked"
                .into(),
        })
    }
}

/// The script that points the clone at `dir` to `canonical`, when its
/// origin is one of `known`: the single plain https origin Aura provisions.
/// A push override or URL rewrite is refused, not overwritten.
///
/// # Errors
/// A name or folder that can't be put in a script.
pub(super) fn refresh_script(
    dir: &str,
    known: &[RepoRef],
    canonical: &RepoRef,
) -> CloudResult<String> {
    let valid = |repo: &RepoRef| RepoRef::from_full_name(&repo.full_name()).as_ref() == Some(repo);
    if dir.contains('\'') || !known.iter().chain([canonical]).all(valid) {
        return Err(refused("invalid repository name or workspace"));
    }
    let new = canonical.https_url();
    let allowed: Vec<String> = known
        .iter()
        .chain([canonical])
        .map(|repo| format!("'{}'", repo.https_url()))
        .collect();
    let allowed = allowed.join("|");
    Ok(format!(
        r#"set -eu
cd '{dir}'
exec 9>"$(git rev-parse --git-common-dir)/aura-repository.lock"
flock -x -w 60 9
raw=$(git config --get-all remote.origin.url)
case "$raw" in {allowed}) ;; *) exit 1 ;; esac
test "$(git remote get-url --all origin)" = "$raw"
test "$(git remote get-url --push --all origin)" = "$raw"
if git config --get-all remote.origin.pushurl >/dev/null; then exit 1; fi
if git config --get-regexp '^url\..*\.(insteadof|pushinsteadof)$' >/dev/null; then exit 1; fi
git remote set-url origin '{new}'"#
    ))
}

#[cfg(test)]
mod tests;
