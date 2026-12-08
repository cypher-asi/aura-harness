//! The checks a branch's protection and rulesets require, the only ones
//! the land step waits for (`docs/merge-queue-runner.md`, "Which GitHub
//! checks gate landing").
//!
//! Both are read with plain read access: the branch's own record
//! (`branches/<name>`, whose `protection` carries its required status
//! checks; the `protection` endpoint itself wants admin) and the active
//! rules that apply to it (`rules/branches/<name>`, repository and
//! organization rulesets alike). A check is named by its check run name
//! or its commit status context, as GitHub matches them.
//!
//! ## Failure modes
//!
//! Any failed or malformed read is an error, never an empty set: an
//! empty set means "wait for no check", so a read that failed must not
//! look like one. The caller then waits for every check.

use super::checks::{MAX_PAGES, PAGE_SIZE};
use super::{ForgeError, GhForge};
use serde::Deserialize;
use std::collections::BTreeSet;

/// `GET repos/<slug>/branches/<name>`, as far as protection goes.
#[derive(Deserialize)]
struct Branch {
    protection: Option<Protection>,
}

#[derive(Deserialize)]
struct Protection {
    #[serde(default)]
    enabled: bool,
    required_status_checks: Option<StatusChecks>,
}

#[derive(Deserialize)]
struct StatusChecks {
    enforcement_level: Option<String>,
    #[serde(default)]
    contexts: Vec<String>,
    #[serde(default)]
    checks: Vec<NamedCheck>,
}

#[derive(Deserialize)]
struct NamedCheck {
    context: String,
}

/// One active rule of `GET repos/<slug>/rules/branches/<name>`.
#[derive(Deserialize)]
struct Rule {
    #[serde(rename = "type")]
    kind: String,
    parameters: Option<RuleParameters>,
}

#[derive(Deserialize)]
struct RuleParameters {
    #[serde(default)]
    required_status_checks: Vec<NamedCheck>,
}

impl Branch {
    /// The checks its classic branch protection requires.
    fn required(self) -> impl Iterator<Item = String> {
        let checks = self
            .protection
            .filter(|protection| protection.enabled)
            .and_then(|protection| protection.required_status_checks)
            .filter(|checks| checks.enforcement_level.as_deref() != Some("off"));
        checks.into_iter().flat_map(|checks| {
            let named = checks.checks.into_iter().map(|check| check.context);
            checks.contexts.into_iter().chain(named)
        })
    }
}

/// The checks the `required_status_checks` rules among `rules` require.
fn ruled(rules: Vec<Rule>) -> impl Iterator<Item = String> {
    rules
        .into_iter()
        .filter(|rule| rule.kind == "required_status_checks")
        .filter_map(|rule| rule.parameters)
        .flat_map(|parameters| parameters.required_status_checks)
        .map(|check| check.context)
}

/// `branch` as one path of a GitHub API URL: its `/` kept (GitHub reads
/// the rest of the path as the name), anything else unsafe escaped.
fn branch_path(branch: &str) -> String {
    let mut path = String::with_capacity(branch.len());
    for byte in branch.bytes() {
        if byte.is_ascii_alphanumeric() || b"-._~/".contains(&byte) {
            path.push(char::from(byte));
        } else {
            path.push_str(&format!("%{byte:02X}"));
        }
    }
    path
}

impl GhForge {
    /// The checks `branch`'s protection and rulesets require, within the
    /// forge's time limit.
    pub(super) async fn read_required_checks(
        &self,
        branch: &str,
    ) -> Result<BTreeSet<String>, ForgeError> {
        tokio::time::timeout(self.timeout, self.read_required(branch))
            .await
            .map_err(|_| {
                ForgeError::Unavailable("reading the required GitHub checks timed out".into())
            })?
    }

    async fn read_required(&self, branch: &str) -> Result<BTreeSet<String>, ForgeError> {
        let path = branch_path(branch);
        let protected: Branch = self.get_ci(&format!("branches/{path}")).await?;
        let mut required: BTreeSet<String> = protected.required().collect();
        required.extend(ruled(self.active_rules(&path).await?));
        Ok(required)
    }

    /// Every active rule that applies to the branch at `path`, page by
    /// page; more than [`MAX_PAGES`] pages is an error.
    async fn active_rules(&self, path: &str) -> Result<Vec<Rule>, ForgeError> {
        let mut rules = Vec::new();
        for page in 1..=MAX_PAGES {
            let endpoint = format!("rules/branches/{path}?per_page={PAGE_SIZE}&page={page}");
            let batch: Vec<Rule> = self.get_ci(&endpoint).await?;
            let last = batch.len() < PAGE_SIZE;
            rules.extend(batch);
            if last {
                return Ok(rules);
            }
        }
        Err(ForgeError::Failed(format!(
            "more than {} rules apply to branch {path}",
            PAGE_SIZE * MAX_PAGES
        )))
    }
}

#[cfg(test)]
mod tests;
