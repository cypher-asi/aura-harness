//! GitHub repository labels parsed from Git remotes.

/// `owner/name` of a repo on github.com.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RepoSlug {
    /// The repo's owner
    pub owner: String,
    /// The repo's name
    pub name: String,
}

impl RepoSlug {
    /// The repo a remote's URL points at, when it is on github.com:
    /// `https://github.com/o/r.git`, `git@github.com:o/r`,
    /// `ssh://git@github.com/o/r`. Credentials in the URL are ignored.
    #[must_use]
    pub fn from_remote_url(url: &str) -> Option<Self> {
        let url = url.trim();
        let (host, path) = match url.split_once("://") {
            Some((_, rest)) => rest.split_once('/')?,
            None => url.split_once(':')?,
        };
        let host = host.rsplit_once('@').map_or(host, |(_, host)| host);
        let host = host.split_once(':').map_or(host, |(host, _)| host);
        if !host.eq_ignore_ascii_case("github.com") && !host.eq_ignore_ascii_case("www.github.com")
        {
            return None;
        }
        let path = path.trim_matches('/');
        let path = path.strip_suffix(".git").unwrap_or(path);
        let (owner, name) = path.split_once('/')?;
        let fine = |part: &str| {
            !part.is_empty()
                && part != "."
                && part != ".."
                && part
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b"-_.".contains(&b))
        };
        (fine(owner) && fine(name)).then(|| Self {
            owner: owner.to_string(),
            name: name.to_string(),
        })
    }
}

impl std::fmt::Display for RepoSlug {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}/{}", self.owner, self.name)
    }
}

/// The GitHub repo `origin` of the repo at `top` points at; `None` when
/// it has no `origin` or it is not on github.com. Runs `git remote
/// get-url` through the queue's own git ([`crate::git`]).
pub async fn origin_slug(top: &std::path::Path) -> Option<RepoSlug> {
    let timeout = std::time::Duration::from_secs(15);
    let url = crate::git::ok(top, &["remote", "get-url", "origin"], timeout)
        .await
        .ok()?;
    RepoSlug::from_remote_url(&url)
}
