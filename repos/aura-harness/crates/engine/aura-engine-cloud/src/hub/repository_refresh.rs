//! Refresh only a placed member's existing repository. The original placement,
//! runner key, attached secret and queue file remain stable across a rename.
//! Updating origin changes no ref or index. Partial delivery is an error; a
//! retry of the same refresh is safe on machines already updated.

use std::collections::BTreeSet;
use std::time::Duration;

use aura_core_types::AgentId;

use super::CloudHub;
use crate::error::{CloudError, CloudResult};
use crate::github::RepoRef;
use crate::machine_env::WORKSPACE_DIR;
use crate::names::{repo_tag, LABEL_INSTALL, LABEL_ROLE};
use crate::queue_runner::{runner_spec, LABEL_REPO, ROLE_QUEUE_RUNNER};
use crate::repos::RepoBinding;

fn refused(message: &str) -> CloudError {
    CloudError::InvalidResponse {
        op: "refresh repository",
        message: message.into(),
    }
}

impl CloudHub {
    /// Update the canonical GitHub name for the placed agent's repository.
    /// The caller checks channel membership; the hub checks placement ownership.
    ///
    /// # Errors
    /// Missing placement, an unverified repository ID, or incomplete delivery
    /// to an existing machine. Never substitutes a fresh queue or checkout.
    pub async fn refresh_repository(
        &self,
        agent: AgentId,
        candidate: &RepoRef,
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
        self.refresh_project_repository(&original, candidate).await
    }

    /// Canonical name and ID kept for the original project remote. The folder and
    /// runner/placement keys are never renamed.
    ///
    /// # Errors
    /// A persisted binding could not be read.
    pub async fn project_repository_binding(
        &self,
        original: &RepoRef,
    ) -> CloudResult<Option<RepoBinding>> {
        self.repo_sync().binding(original).await
    }

    /// Shared update for the local channel editor and the authenticated agent tool.
    /// `original` comes from trusted project state, not the edit field.
    ///
    /// # Errors
    /// No pinned ID, the proposed name identifies another repo, or a clone
    /// could not be updated. Retry an interrupted delivery with the same name.
    pub async fn refresh_project_repository(
        &self,
        original: &RepoRef,
        candidate: &RepoRef,
    ) -> CloudResult<RepoBinding> {
        let _guard = self.repository_refresh.lock().await;
        let (machines, install) = {
            let placements = self.placements.lock();
            let machines = placements
                .agents
                .values()
                .filter(|p| p.repo.as_ref() == Some(original))
                .map(|p| p.machine.clone())
                .collect::<BTreeSet<_>>();
            (machines, placements.install.clone())
        };
        let sync = self.repo_sync();
        let previous = sync
            .binding(original)
            .await?
            .ok_or_else(|| refused("no previously verified repository ID"))?;
        let binding = sync.refresh(original, candidate).await?;
        let selector = [
            format!("{LABEL_INSTALL}={install}"),
            format!("{LABEL_ROLE}={ROLE_QUEUE_RUNNER}"),
            format!("{LABEL_REPO}={}", repo_tag(&original.full_name())),
        ];
        let runners = self.fleet.provider().list(&selector).await?;
        for runner in runners {
            let spec = runner_spec(&runner.name, &original.full_name());
            self.deliver_name(
                &runner.name,
                &spec.repo.to_string_lossy(),
                original,
                &previous.canonical,
                &binding,
            )
            .await?;
        }
        for machine in machines {
            self.deliver_name(
                &machine,
                WORKSPACE_DIR,
                original,
                &previous.canonical,
                &binding,
            )
            .await?;
        }
        Ok(binding)
    }

    async fn deliver_name(
        &self,
        machine: &str,
        dir: &str,
        original: &RepoRef,
        previous: &RepoRef,
        binding: &RepoBinding,
    ) -> CloudResult<()> {
        let command = refresh_script(dir, original, previous, &binding.canonical)?;
        let out = self
            .fleet
            .provider()
            .exec(machine, &command, None, Duration::from_secs(90))
            .await?;
        if out.success() {
            Ok(())
        } else {
            Err(CloudError::ExecFailed { machine:machine.into(), command:"refresh verified repository name".into(), exit_code:out.exit_code, stderr:"clone unavailable or origin has an unexpected fetch/push destination; no checkout reset".into() })
        }
    }
}

/// Restrict this operation to the single, plain HTTPS origin that Aura provisions.
/// Don't silently overwrite a push override or accept a rewrite to another host.
fn refresh_script(
    dir: &str,
    original: &RepoRef,
    previous: &RepoRef,
    canonical: &RepoRef,
) -> CloudResult<String> {
    if dir.contains('\'')
        || [original, previous, canonical]
            .into_iter()
            .any(|repo| RepoRef::from_full_name(&repo.full_name()).as_ref() != Some(repo))
    {
        return Err(refused("invalid repository name or workspace"));
    }
    let (old, prior, new) = (
        original.https_url(),
        previous.https_url(),
        canonical.https_url(),
    );
    Ok(format!(
        r#"set -eu
cd '{dir}'
exec 9>"$(git rev-parse --git-common-dir)/aura-repository.lock"
flock -x -w 60 9
raw=$(git config --get-all remote.origin.url)
case "$raw" in '{old}'|'{prior}'|'{new}') ;; *) exit 1 ;; esac
test "$(git remote get-url --all origin)" = "$raw"
test "$(git remote get-url --push --all origin)" = "$raw"
if git config --get-all remote.origin.pushurl >/dev/null; then exit 1; fi
# Require the provisioned direct HTTPS transport, including for the new URL.
if git config --get-regexp '^url\..*\.(insteadof|pushinsteadof)$' >/dev/null; then exit 1; fi
git remote set-url origin '{new}'"#
    ))
}

#[cfg(test)]
mod tests;
