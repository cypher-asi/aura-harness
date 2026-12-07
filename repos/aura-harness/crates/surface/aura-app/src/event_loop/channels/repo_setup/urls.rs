//! When two remote URLs name the same repo, and what to call a repo's
//! remote, from its URL alone (no network).
//!
//! # Decisions
//!
//! - **A URL reduces to a [`RepoKey`]**: its host and its path. The user,
//!   the port and the scheme are dropped, so `git@github.com:o/r.git`,
//!   `ssh://git@github.com:22/o/r` and `https://github.com/o/r/` meet.
//!   A leading `www.` on the host is dropped too.
//! - **A host's path ignores case**: GitHub, GitLab and Bitbucket treat
//!   `Owner/Repo` and `owner/repo` as one repo. A trailing `/` and one
//!   `.git` are trimmed from it.
//! - **A local path keeps its case** (Linux folders are case-sensitive),
//!   with only the trailing `/` and `.git` trimmed; `file://` URLs are
//!   local paths.
//! - **A renamed repo is not seen here**: `zero-id` and `zauth` are two
//!   keys. Whether two keys are one repo under two names is asked of the
//!   remotes themselves (see `switch`).

/// What names a repo in a remote URL.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum RepoKey {
    /// A repo on a host, over https, ssh, git or scp-style
    Hosted {
        /// Lowercase, without user, port or `www.`
        host: String,
        /// Lowercase, without the leading and trailing `/` and `.git`
        path: String,
    },
    /// A repo in a local folder
    Local(String),
}

impl RepoKey {
    /// The repo `url` names.
    pub(super) fn of(url: &str) -> Self {
        let url = url.trim();
        if let Some((scheme, rest)) = url.split_once("://") {
            if scheme.eq_ignore_ascii_case("file") {
                return Self::Local(trim_path(rest).to_string());
            }
            let (authority, path) = rest.split_once('/').unwrap_or((rest, ""));
            return Self::hosted(authority, path);
        }
        match url.split_once(':') {
            Some((host, path)) if !host.is_empty() && !host.contains('/') => {
                Self::hosted(host, path)
            }
            _ => Self::Local(trim_path(url).to_string()),
        }
    }

    fn hosted(authority: &str, path: &str) -> Self {
        let host = authority
            .rsplit_once('@')
            .map_or(authority, |(_, host)| host);
        let host = host.split_once(':').map_or(host, |(host, _)| host);
        let host = host.to_ascii_lowercase();
        let host = match host.strip_prefix("www.") {
            Some(bare) => bare.to_string(),
            None => host,
        };
        let path = trim_path(path).trim_start_matches('/');
        Self::Hosted {
            host,
            path: path.to_ascii_lowercase(),
        }
    }

    /// The repo's own name: the last part of its path, e.g. `zero-id`.
    pub(super) fn name(&self) -> &str {
        let path = match self {
            Self::Hosted { path, .. } | Self::Local(path) => path,
        };
        path.rsplit('/').next().unwrap_or(path)
    }
}

/// `path` without its trailing `/`s and one `.git`.
fn trim_path(path: &str) -> &str {
    let path = path.trim_end_matches('/');
    let path = path.strip_suffix(".git").unwrap_or(path);
    path.trim_end_matches('/')
}

/// Whether remote URLs `a` and `b` name the same repo, by their
/// [`RepoKey`]s.
pub(super) fn same_repo(a: &str, b: &str) -> bool {
    RepoKey::of(a) == RepoKey::of(b)
}

#[cfg(test)]
mod tests {
    use super::{same_repo, RepoKey};

    #[test]
    fn urls_name_the_same_repo_whatever_their_spelling() {
        for (a, b) in [
            (
                "https://github.com/acme/site.git",
                "https://github.com/acme/site",
            ),
            (
                "https://github.com/acme/site/",
                "https://github.com/acme/site.git/",
            ),
            (
                "git@github.com:Acme/Site.git",
                "https://github.com/acme/site",
            ),
            (
                "ssh://git@github.com:22/acme/site",
                "https://github.com/acme/site",
            ),
            (
                "ssh://git@github.com/acme/site.git",
                "git@github.com:acme/site",
            ),
            (
                "https://user:token@GitHub.com/acme/site",
                "https://www.github.com/acme/site",
            ),
            (
                "git@gitlab.com:group/sub/site.git",
                "https://gitlab.com/group/sub/site",
            ),
            ("/srv/git/site.git", "/srv/git/site/"),
            ("file:///srv/git/site", "/srv/git/site.git"),
        ] {
            assert!(same_repo(a, b), "{a} {b}");
            assert!(same_repo(b, a), "{b} {a}");
        }
    }

    #[test]
    fn urls_of_other_repos_differ() {
        for (a, b) in [
            (
                "https://github.com/acme/site",
                "https://github.com/acme/other",
            ),
            (
                "https://github.com/acme/site",
                "https://github.com/other/site",
            ),
            (
                "https://github.com/acme/site",
                "https://gitlab.com/acme/site",
            ),
            (
                "https://github.com/cypher-asi/zero-id.git",
                "https://github.com/cypher-asi/zauth",
            ),
            ("/srv/git/site", "/srv/git/other"),
            ("/srv/git/Site", "/srv/git/site"),
            ("/srv/git/site", "https://srv/git/site"),
        ] {
            assert!(!same_repo(a, b), "{a} {b}");
        }
    }

    #[test]
    fn a_repo_is_named_by_the_last_part_of_its_path() {
        for (url, name) in [
            ("https://github.com/cypher-asi/zero-id.git", "zero-id"),
            ("git@github.com:Acme/Site", "site"),
            ("/srv/git/site.git/", "site"),
            ("site", "site"),
        ] {
            assert_eq!(RepoKey::of(url).name(), name, "{url}");
        }
    }
}
