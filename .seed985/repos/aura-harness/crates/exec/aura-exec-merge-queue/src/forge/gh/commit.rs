//! Best-effort object identity for a push, captured before it enters the queue.

use super::{GhForge, RepoSlug};
use crate::entry::QueuedPush;
use crate::git;
use serde::Deserialize;
use std::path::Path;
use std::time::Duration;

impl GhForge {
    pub(crate) async fn intake_commit_node(top: &Path, push: &QueuedPush) -> Option<String> {
        let head = &push.head;
        if head.len() != 40 || !head.bytes().all(|b| b.is_ascii_hexdigit()) {
            return None;
        }
        let remote = push.remote.as_deref()?;
        // Both scanned heads and forwarded pushes reach this path. Don't pick
        // a repo when the fetch and push destinations disagree or are ambiguous.
        let budget = Duration::from_secs(3);
        tokio::time::timeout(budget, async {
            let fetch = git::ok(top, &["remote", "get-url", "--all", "--", remote], budget)
                .await
                .ok()?;
            let dest = git::ok(
                top,
                &["remote", "get-url", "--push", "--all", "--", remote],
                budget,
            )
            .await
            .ok()?;
            let slug = verified_repo(&fetch, &dest)?;
            let path = format!("repos/{slug}/git/commits/{head}");
            let json = Self::new(slug)
                .gh(
                    &["api", "--method", "GET", "--hostname", "github.com", &path],
                    None,
                )
                .await
                .ok()?;
            verified_node(&json, head)
        })
        .await
        .ok()
        .flatten()
    }
}

/// A single, unambiguous GitHub destination for both reads and writes.
fn verified_repo(fetch: &str, push: &str) -> Option<RepoSlug> {
    let slug = |url: &str| {
        if url.lines().count() != 1 {
            return None;
        }
        match url.split_once("://") {
            Some(("https" | "ssh", _)) => (),
            None if url.starts_with("git@github.com:") => (),
            _ => return None,
        }
        RepoSlug::from_remote_url(url)
    };
    let repo = slug(fetch)?;
    (repo == slug(push)?).then_some(repo)
}

fn verified_node(json: &str, head: &str) -> Option<String> {
    #[derive(Deserialize)]
    struct Commit {
        sha: String,
        node_id: String,
    }
    let commit: Commit = serde_json::from_str(json).ok()?;
    (commit.sha.eq_ignore_ascii_case(head) && !commit.node_id.trim().is_empty())
        .then_some(commit.node_id)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn intake_requires_one_matching_github_destination() {
        let fetch = "https://github.com/o/r.git";
        let push = "git@github.com:o/r";
        assert!(verified_repo(fetch, push).is_some());
        assert!(verified_repo(fetch, "git@github.com:o/fork").is_none());
        assert!(verified_repo(fetch, &format!("{push}\n{push}")).is_none());
        let local = "file://github.com/o/r";
        assert!(verified_repo(local, local).is_none());
    }

    #[test]
    fn only_the_requested_commit_supplies_a_node() {
        let json = r#"{"sha":"abc","node_id":"C_recorded"}"#;
        assert_eq!(verified_node(json, "abc").as_deref(), Some("C_recorded"));
        assert_eq!(verified_node(json, "def"), None);
        assert_eq!(verified_node(r#"{"sha":"abc"}"#, "abc"), None);
    }
}
