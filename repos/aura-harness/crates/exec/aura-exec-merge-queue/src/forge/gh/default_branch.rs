//! Setting a repo's default branch on GitHub: the target the queue just
//! created on an empty repo, in place of the agent branch GitHub made the
//! default when it was pushed first (`integrate::first`).

use super::super::ForgeError;
use super::GhForge;

impl GhForge {
    /// `gh api --method PATCH repos/<slug> -f default_branch=<branch>`.
    pub(super) async fn patch_default_branch(&self, branch: &str) -> Result<(), ForgeError> {
        let path = format!("repos/{}", self.slug);
        let field = format!("default_branch={branch}");
        self.gh(
            &["api", "--method", "PATCH", &path, "-f", &field, "--silent"],
            None,
        )
        .await
        .map(drop)
    }
}

#[cfg(all(test, unix))]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used)]

    use super::super::RepoSlug;
    use super::*;
    use crate::forge::Forge;
    use std::os::unix::fs::PermissionsExt;

    #[tokio::test]
    async fn the_default_branch_is_set_with_one_api_patch() {
        let dir = tempfile::tempdir().unwrap();
        let said = dir.path().join("args");
        let program = dir.path().join("gh");
        let script = format!("#!/bin/sh\necho \"$@\" > '{}'\n", said.display());
        std::fs::write(&program, script).unwrap();
        std::fs::set_permissions(&program, std::fs::Permissions::from_mode(0o755)).unwrap();
        let slug = RepoSlug::from_remote_url("https://github.com/o/r.git").unwrap();
        let forge = GhForge::new(slug).with_program(program);
        forge.set_default_branch("main").await.unwrap();
        let args = std::fs::read_to_string(&said).unwrap();
        assert_eq!(
            args.trim(),
            "api --method PATCH repos/o/r -f default_branch=main --silent"
        );
    }
}
