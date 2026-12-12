//! GitHub repositories named in prose or a code span, by shape alone:
//! `owner/repo`, `owner/repo#12`, and a GitHub page with or without its
//! scheme. Where each goes, and why a click on `owner/repo` asks the
//! workspace first, is told in `app::file_links::repo`.
//!
//! An `owner/repo` is read as one only where it already reads as a path
//! (`identifiers`), names no file, is two segments of names GitHub
//! allows, and its owner is not a branch's prefix ([`BRANCH_PREFIXES`]):
//! so `and/or`, `aura/x-rus401` and `src/lib.rs` are left alone.

use super::identifiers::{all_digits, file_path, is_path};
use crate::app::chat_links::{is_openable_url, strip_prefix_ignore_case};
use crate::app::file_links::{github_url, is_repo_owner, is_repo_slug, repo_link_url};
use std::sync::Arc;

/// First segments of branch and remote names, never a repo's owner here:
/// `aura/x-rus401`, `feature/queue_ids`, `origin/main`.
const BRANCH_PREFIXES: &[&str] = &[
    "aura",
    "feature",
    "feat",
    "fix",
    "bugfix",
    "hotfix",
    "release",
    "chore",
    "docs",
    "refactor",
    "test",
    "ci",
    "wip",
    "dev",
    "origin",
    "upstream",
    "dependabot",
    "renovate",
    "claude",
    "codex",
    "copilot",
    "cursor",
];

/// Hosts of GitHub's pages, as written before the path.
const GITHUB_HOSTS: [&str; 2] = ["github.com/", "www.github.com/"];

/// Where `token`, its punctuation trimmed, links when it names a GitHub
/// repo, an issue of one or a page of GitHub.
pub(super) fn repo_link(token: &str) -> Option<Arc<str>> {
    github_page(token)
        .or_else(|| issue_ref(token))
        .map(Arc::from)
        .or_else(|| repo_ref(token).map(repo_link_url))
}

/// Whether `token` is a reference only this module reads, which
/// `identifiers` would not find: an issue's or a GitHub page's.
pub(super) fn is_github_ref(token: &str) -> bool {
    github_page(token).is_some() || issue_ref(token).is_some()
}

/// `github.com/owner/...`, its scheme optional, as an `https` URL that
/// may be opened.
fn github_page(token: &str) -> Option<String> {
    let bare = strip_prefix_ignore_case(token, "https://")
        .or_else(|| strip_prefix_ignore_case(token, "http://"))
        .unwrap_or(token);
    let path = GITHUB_HOSTS
        .iter()
        .find_map(|host| strip_prefix_ignore_case(bare, host))?;
    let owner = path.split(['/', '#', '?']).next().unwrap_or_default();
    let url = format!("https://github.com/{path}");
    (is_repo_owner(owner) && is_openable_url(&url)).then_some(url)
}

/// `owner/repo#12`, as the page of issue or pull request 12.
fn issue_ref(token: &str) -> Option<String> {
    let (slug, number) = token.split_once('#')?;
    let is_ref = all_digits(number) && is_repo_slug(slug) && !is_branch(slug);
    is_ref.then(|| format!("{}/issues/{number}", github_url(slug)))
}

/// `owner/repo`: a path by its shape that names no file, with names
/// GitHub allows and an owner no branch starts with.
fn repo_ref(token: &str) -> Option<&str> {
    let is_ref = is_repo_slug(token) && is_path(token) && file_path(token).is_none();
    (is_ref && !is_branch(token)).then_some(token)
}

/// Whether `slug`'s first segment starts a branch's or remote's name.
fn is_branch(slug: &str) -> bool {
    let owner = slug.split('/').next().unwrap_or_default();
    BRANCH_PREFIXES
        .iter()
        .any(|prefix| owner.eq_ignore_ascii_case(prefix))
}

#[cfg(test)]
mod tests {
    use super::repo_link;

    fn link(token: &str) -> Option<String> {
        repo_link(token).map(|url| url.to_string())
    }

    #[test]
    fn repos_issues_and_github_pages_link_where_they_go() {
        for (token, url) in [
            (
                "cypher-asi/aura-billing",
                "aura-repo:cypher-asi/aura-billing",
            ),
            ("cypher-asi/old-billing", "aura-repo:cypher-asi/old-billing"),
            ("rust-lang/rust", "aura-repo:rust-lang/rust"),
            ("tokio-rs/tokio_util", "aura-repo:tokio-rs/tokio_util"),
            (
                "cypher-asi/aura-billing#12",
                "https://github.com/cypher-asi/aura-billing/issues/12",
            ),
            (
                "facebook/react#7",
                "https://github.com/facebook/react/issues/7",
            ),
            (
                "github.com/cypher-asi/aura-billing",
                "https://github.com/cypher-asi/aura-billing",
            ),
            (
                "www.github.com/o-1/r/blob/main/src/a.rs",
                "https://github.com/o-1/r/blob/main/src/a.rs",
            ),
            (
                "https://github.com/cypher-asi/aura-billing/pull/3",
                "https://github.com/cypher-asi/aura-billing/pull/3",
            ),
        ] {
            assert_eq!(link(token).as_deref(), Some(url), "{token}");
        }
    }

    #[test]
    fn branches_words_files_and_bad_names_do_not_link() {
        for token in [
            "aura/x-rus1",
            "feature/queue_ids",
            "origin/main-2",
            "Fix/some-thing",
            "and/or",
            "TCP/IP",
            "facebook/react",
            "RUS386/RUS387",
            "-a/b-c",
            "a--b/c-d",
            "a/b/c-d",
            "vercel/next.js",
            "my-app/Makefile",
            "src/lib.rs",
            "cypher-asi/aura-billing:12",
            "cypher-asi/aura-billing#x",
            "aura/x-rus1#12",
            "./cypher-asi/aura-billing",
            "cypher-asi/",
            "github.com/",
            "github.com/-x/y",
            "gitlab.com/a-b/c",
        ] {
            assert_eq!(link(token), None, "{token}");
        }
    }
}
