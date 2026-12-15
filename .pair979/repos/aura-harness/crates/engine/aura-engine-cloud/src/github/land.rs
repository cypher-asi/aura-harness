//! The merge queue runner's installation tokens ([`RepoTokens::mint_land`]):
//! a member's permissions, `workflows` write and commit `statuses` write,
//! which only the runner asks for. An installation that hasn't granted
//! one of those ([`OPTIONAL`]) still gives the runner a token for
//! everything else: the permission is dropped and the mint asked again,
//! logged, and asked for again on the next mint.
//!
//! [`RepoTokens::mint_land`]: crate::github::RepoTokens::mint_land

use serde_json::Value;

use super::super::workflows::{is_ungranted_permission, OPTIONAL};
use super::rest::Answer;
use super::{GithubApp, GithubError, RepoRef};

impl GithubApp {
    /// [`Self::request_token`] for `repo` (restricted to `id` when given);
    /// when GitHub answers that the installation doesn't grant some of
    /// `permissions`, the [`OPTIONAL`] ones asked are dropped, one alone
    /// first, then all, until GitHub grants the rest. `permissions` is
    /// left as the request that was answered.
    pub(super) async fn request_granting(
        &self,
        jwt: &str,
        installation: u64,
        (repo, id): (&RepoRef, Option<u64>),
        permissions: &mut Value,
    ) -> Result<Answer, GithubError> {
        let mut answer = self
            .request_token(jwt, installation, repo, id, permissions)
            .await?;
        if !refused(&answer) {
            return Ok(answer);
        }
        for dropped in drops(permissions) {
            let mut fewer = permissions.clone();
            if let Some(map) = fewer.as_object_mut() {
                for name in &dropped {
                    map.remove(*name);
                }
            }
            answer = self
                .request_token(jwt, installation, repo, id, &fewer)
                .await?;
            if !refused(&answer) {
                // An installation without Workflows or Commit statuses
                // write still gets a token for everything else.
                tracing::info!(
                    %repo,
                    installation_id = installation,
                    dropped = ?dropped,
                    "the App's installation doesn't grant these permissions, so this token \
                     goes without them (no .github/workflows changes without workflows, no \
                     merge queue status without statuses); once granted on GitHub, the next \
                     mint has them"
                );
                *permissions = fewer;
                return Ok(answer);
            }
        }
        Ok(answer)
    }
}

/// Whether `answer` is GitHub refusing permissions the installation
/// doesn't grant.
fn refused(answer: &Answer) -> bool {
    answer.0 == 422 && is_ungranted_permission(&answer.1)
}

/// The sets of [`OPTIONAL`] permissions in `permissions` to try without,
/// in order: each alone, then all of them.
fn drops(permissions: &Value) -> Vec<Vec<&'static str>> {
    let asked: Vec<&'static str> = OPTIONAL
        .into_iter()
        .filter(|name| permissions.get(name).is_some())
        .collect();
    let mut drops: Vec<Vec<&'static str>> = asked.iter().map(|name| vec![*name]).collect();
    if asked.len() > 1 {
        drops.push(asked);
    }
    drops
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn each_optional_permission_is_dropped_alone_before_all() {
        let land = GithubApp::land_permissions();
        assert_eq!(
            drops(&land),
            [
                vec!["workflows"],
                vec!["statuses"],
                vec!["workflows", "statuses"]
            ]
        );
        assert_eq!(
            drops(&json!({"contents": "write", "statuses": "write"})),
            [vec!["statuses"]]
        );
        assert!(drops(&GithubApp::member_permissions()).is_empty());
    }

    /// Only the runner's token may post the `aura/merge-queue` status or
    /// change workflows: a member's and a reader's never ask for
    /// `statuses`, `checks` or `workflows`.
    #[test]
    fn only_the_land_token_asks_for_statuses_and_workflows() {
        for asked in [
            GithubApp::member_permissions(),
            super::super::read::read_permissions(),
        ] {
            for name in ["statuses", "checks", "workflows"] {
                assert!(asked.get(name).is_none(), "{name} in {asked}");
            }
        }
        let land = GithubApp::land_permissions();
        for name in ["contents", "pull_requests", "workflows", "statuses"] {
            assert_eq!(land[name], "write", "{name} in {land}");
        }
        assert!(land.get("checks").is_none(), "{land}");
    }
}
