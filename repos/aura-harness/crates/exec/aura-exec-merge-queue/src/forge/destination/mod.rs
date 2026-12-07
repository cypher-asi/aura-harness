//! Cloud runner push identity. Ask git about push URLs, not fetch URLs:
//! pushurl and pushInsteadOf can make those entirely different repositories.

use super::{GhForge, RepoSlug};
use crate::{git, QueueError, GIT_TIMEOUT};
use std::path::Path;

fn refused() -> QueueError {
    QueueError::Corrupt("could not verify runner push destination against its repository ID".into())
}

/// The hosted runner is provisioned with a plain github.com HTTPS remote.
/// Reject helpers, alternate ports, ambiguous paths and multi-target pushes.
fn push_slug(urls: &str) -> Result<RepoSlug, QueueError> {
    let path = urls
        .strip_prefix("https://github.com/")
        .ok_or_else(refused)?;
    let slug = RepoSlug::from_remote_url(urls).ok_or_else(refused)?;
    if path.strip_suffix(".git").unwrap_or(path) != slug.to_string() {
        return Err(refused());
    }
    Ok(slug)
}

/// Hold this until the git or forge command returns. Delivery of a verified
/// rename takes the same lock before changing the clone's origin.
#[must_use]
pub(crate) struct VerifiedPush {
    _lock: crate::lock::FileLock,
    pub(crate) slug: RepoSlug,
}

pub(crate) async fn verify_push(
    top: &Path,
    remote: &str,
    expected: u64,
) -> Result<VerifiedPush, QueueError> {
    verify_push_with(top, remote, expected, GhForge::new).await
}

pub(super) async fn verify_push_with(
    top: &Path,
    remote: &str,
    expected: u64,
    client: impl Fn(RepoSlug) -> GhForge,
) -> Result<VerifiedPush, QueueError> {
    if remote.starts_with('-') || remote.is_empty() {
        return Err(refused());
    }
    let path = git::common_dir(top, GIT_TIMEOUT)
        .await?
        .join("aura-repository.lock");
    let lock =
        tokio::task::spawn_blocking(move || crate::lock::FileLock::shared(&path, GIT_TIMEOUT))
            .await
            .map_err(|_| refused())??;
    let urls = git::ok(
        top,
        &["remote", "get-url", "--push", "--all", "--", remote],
        GIT_TIMEOUT,
    )
    .await
    .map_err(|_| refused())?;
    let slug = push_slug(&urls)?;
    let fetch_urls = git::ok(
        top,
        &["remote", "get-url", "--all", "--", remote],
        GIT_TIMEOUT,
    )
    .await
    .map_err(|_| refused())?;
    let fetch = push_slug(&fetch_urls)?;
    if fetch != slug {
        verify_id(
            expected,
            client(fetch).repository_id().await.map_err(|_| refused())?,
        )?;
    }
    let actual = client(slug.clone())
        .repository_id()
        .await
        .map_err(|_| refused())?;
    verify_id(expected, actual)?;
    Ok(VerifiedPush { _lock: lock, slug })
}

fn verify_id(expected: u64, actual: u64) -> Result<(), QueueError> {
    if expected == actual && actual != 0 {
        Ok(())
    } else {
        Err(refused())
    }
}

#[cfg(test)]
mod tests;
