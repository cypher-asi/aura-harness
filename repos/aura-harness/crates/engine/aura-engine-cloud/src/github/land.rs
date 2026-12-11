//! The merge queue runner's installation tokens ([`RepoTokens::mint_land`]):
//! a member's permissions and `workflows` write, which only the runner
//! asks for. An installation that hasn't granted `workflows` still gives
//! the runner a token for everything else: the permission is dropped and
//! the mint asked again, logged, and asked for again on the next mint.
//!
//! [`RepoTokens::mint_land`]: crate::github::RepoTokens::mint_land

use serde_json::Value;
use zeroize::Zeroizing;

use super::super::workflows::is_ungranted_permission;
use super::{GithubApp, GithubError, RepoRef};

impl GithubApp {
    /// [`Self::request_token`] for `repo` (restricted to `id` when given);
    /// when GitHub answers that the installation doesn't grant
    /// `workflows`, it is taken out of `permissions` and asked again.
    pub(super) async fn request_granting(
        &self,
        jwt: &str,
        installation: u64,
        (repo, id): (&RepoRef, Option<u64>),
        permissions: &mut Value,
    ) -> Result<(u16, Zeroizing<String>), GithubError> {
        let answer = self
            .request_token(jwt, installation, repo, id, permissions)
            .await?;
        if answer.0 != 422 || !is_ungranted_permission(&answer.1) || !drop_workflows(permissions) {
            return Ok(answer);
        }
        // An installation without Workflows write still gets a token for
        // everything else.
        tracing::info!(
            %repo,
            installation_id = installation,
            "the App's installation doesn't grant Workflows write, so this token can't \
             change .github/workflows; once it is granted on GitHub, the next mint has it"
        );
        self.request_token(jwt, installation, repo, id, permissions)
            .await
    }
}

/// Take `workflows` out of `permissions`; whether it was there.
fn drop_workflows(permissions: &mut Value) -> bool {
    permissions
        .as_object_mut()
        .and_then(|map| map.remove("workflows"))
        .is_some()
}
