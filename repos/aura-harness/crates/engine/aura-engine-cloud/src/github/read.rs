//! Read-only installation tokens ([`RepoTokens::mint_read`]): one
//! repository, `contents: read` alone, for machines that only fetch.
//!
//! [`RepoTokens::mint_read`]: crate::github::RepoTokens::mint_read

use serde_json::{json, Value};

use super::{rest, GithubApp, GithubError, RepoRef, RepoToken};

/// What a read-only token asks for; GitHub adds `metadata: read`.
pub(super) fn read_permissions() -> Value {
    json!({"contents": "read"})
}

impl GithubApp {
    /// A `contents: read` token for `repo`, restricted to repository `id`
    /// when given. Nothing is dropped and retried: an installation that
    /// can't grant read access to its repository can't grant anything.
    pub(super) async fn mint_read_only(
        &self,
        repo: &RepoRef,
        id: Option<u64>,
    ) -> Result<RepoToken, GithubError> {
        const OP: &str = "read token mint";
        let jwt = self.app_jwt().await?;
        let Some(installation) = self.installation(repo, &jwt).await? else {
            return Err(self.not_installed(repo).await);
        };
        let (status, body) = self
            .request_token(&jwt, installation.id, repo, id, &read_permissions())
            .await?;
        match status {
            200 | 201 => {
                let (token, _) = Self::parse_grant(OP, &body, repo, id)?;
                tracing::info!(
                    repo = %token.canonical,
                    repository_id = token.repository_id,
                    installation_id = installation.id,
                    "minted read-only repository-scoped GitHub App token"
                );
                Ok(token)
            }
            // The installation is gone, or no longer includes the repo.
            404 | 422 => {
                self.installations.lock().remove(repo);
                Err(self.not_installed(repo).await)
            }
            _ => Err(rest::api_error(OP, status, &body)),
        }
    }
}
