//! The repo's numeric id on github.com, which pins the runner's
//! destination to the repo its label named when it was saved.

use super::{ForgeError, GhForge};

impl GhForge {
    /// Resolve this label on github.com, never against the CLI's default host.
    ///
    /// # Errors
    /// The repository metadata could not be read or has no positive numeric ID.
    pub async fn repository_id(&self) -> Result<u64, ForgeError> {
        let path = format!("repos/{}", self.slug);
        let id = self
            .gh_unchecked(
                &["api", "--hostname", "github.com", &path, "--jq", ".id"],
                None,
            )
            .await?;
        id.parse()
            .ok()
            .filter(|id| *id > 0)
            .ok_or_else(|| ForgeError::Failed("missing GitHub repository ID".into()))
    }
}
