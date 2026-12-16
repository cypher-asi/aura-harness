//! Listing a branch's PRs in one state: the open one the queue lands
//! through, or the newest merged one.

use super::{parse_prs, GhForge, PR_FIELDS};
use crate::forge::{ForgeError, PrRequest, PullRequest};

impl GhForge {
    /// The open PR `request` asks for, if there is one.
    pub(super) async fn list_open(
        &self,
        request: &PrRequest<'_>,
    ) -> Result<Option<PullRequest>, ForgeError> {
        self.list_in_state(request.branch, request.target, "open")
            .await
    }

    /// The first PR of `branch` into `target` that `gh pr list` gives in
    /// `state` (`open`, `merged`): the newest.
    pub(super) async fn list_in_state(
        &self,
        branch: &str,
        target: &str,
        state: &str,
    ) -> Result<Option<PullRequest>, ForgeError> {
        let repo = self.slug.to_string();
        let listed = self
            .gh(
                &[
                    "pr", "list", "--repo", &repo, "--head", branch, "--base", target, "--state",
                    state, "--limit", "1", "--json", PR_FIELDS,
                ],
                None,
            )
            .await?;
        Ok(parse_prs(&listed)?.into_iter().next())
    }
}
