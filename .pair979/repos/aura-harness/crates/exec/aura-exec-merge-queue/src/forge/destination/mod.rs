//! Cloud runner push identity. Ask git about push URLs, not fetch URLs:
//! pushurl and pushInsteadOf can make those entirely different repositories.
//!
//! Every refusal is [`QueueError::UnverifiedDestination`] with its cause:
//! the queue holds on it rather than failing an entry, and the cause tells
//! a lookup GitHub refused (a cloud runner's expired token) from a real
//! mismatch (an origin repointed to another repository). URLs are never
//! quoted, since one that isn't plain could carry credentials.

use super::{ForgeError, GhForge, RepoSlug};
use crate::{git, QueueError, GIT_TIMEOUT};
use std::path::Path;

fn refused(why: impl Into<String>) -> QueueError {
    QueueError::UnverifiedDestination(why.into())
}

/// The hosted runner is provisioned with a plain github.com HTTPS remote.
/// Reject helpers, alternate ports, ambiguous paths and multi-target pushes.
fn push_slug(urls: &str) -> Result<RepoSlug, QueueError> {
    let not_plain = || refused("its URL is not one plain https://github.com/owner/repo URL");
    let path = urls
        .strip_prefix("https://github.com/")
        .ok_or_else(not_plain)?;
    let slug = RepoSlug::from_remote_url(urls).ok_or_else(not_plain)?;
    if path.strip_suffix(".git").unwrap_or(path) != slug.to_string() {
        return Err(not_plain());
    }
    Ok(slug)
}

/// The repository `remote`'s URLs name; `push` reads its push URLs.
async fn remote_slug(top: &Path, remote: &str, push: bool) -> Result<RepoSlug, QueueError> {
    let mut args = vec!["remote", "get-url"];
    if push {
        args.push("--push");
    }
    args.extend(["--all", "--", remote]);
    let which = if push { "push" } else { "fetch" };
    let urls = git::ok(top, &args, GIT_TIMEOUT)
        .await
        .map_err(|e| refused(format!("reading remote `{remote}`'s {which} URL: {e}")))?;
    push_slug(&urls).map_err(|e| match e {
        QueueError::UnverifiedDestination(why) => {
            refused(format!("remote `{remote}`'s {which} URL: {why}"))
        }
        other => other,
    })
}

/// `slug`'s ID on GitHub, which must be `expected`.
async fn check_id(forge: GhForge, slug: &RepoSlug, expected: u64) -> Result<(), QueueError> {
    let actual = forge
        .repository_id()
        .await
        .map_err(|e| refused(lookup_failed(slug, &e)))?;
    verify_id(expected, actual).map_err(|_| {
        refused(format!(
            "{slug} has repository ID {actual}, not the pinned {expected}"
        ))
    })
}

/// Why `slug`'s ID couldn't be read, with a hint when GitHub refused the
/// login: a cloud runner's token is its hub's, renewed through boxd.
fn lookup_failed(slug: &RepoSlug, error: &ForgeError) -> String {
    let said = error.to_string();
    let lower = said.to_ascii_lowercase();
    let hint = if lower.contains("401") || lower.contains("credentials") {
        " (a cloud runner's GitHub token is its hub's repository secret, renewed through boxd; \
         it works again once the hub renews it)"
    } else {
        ""
    };
    format!("looking up {slug}'s repository ID: {said}{hint}")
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
        return Err(refused(format!("`{remote}` is not a remote's name")));
    }
    let path = git::common_dir(top, GIT_TIMEOUT)
        .await
        .map_err(|e| refused(format!("finding the clone's git folder: {e}")))?
        .join("aura-repository.lock");
    let lock =
        tokio::task::spawn_blocking(move || crate::lock::FileLock::shared(&path, GIT_TIMEOUT))
            .await
            .map_err(|e| refused(format!("taking the repository lock: {e}")))?
            .map_err(|e| refused(format!("taking the repository lock: {e}")))?;
    let slug = remote_slug(top, remote, true).await?;
    let fetch = remote_slug(top, remote, false).await?;
    if fetch != slug {
        check_id(client(fetch.clone()), &fetch, expected).await?;
    }
    check_id(client(slug.clone()), &slug, expected).await?;
    Ok(VerifiedPush { _lock: lock, slug })
}

fn verify_id(expected: u64, actual: u64) -> Result<(), QueueError> {
    if expected == actual && actual != 0 {
        Ok(())
    } else {
        Err(refused("repository IDs differ"))
    }
}

#[cfg(test)]
mod tests;
