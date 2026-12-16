//! The repo a new channel's folder is set up with
//! ([`UiEvent::CreateChannel`](super::UiEvent::CreateChannel)'s `repo`),
//! and the repo URLs the new-channel form takes.
//!
//! A URL is `owner/name` on GitHub, expanded to
//! `https://github.com/owner/name.git`, an `https://`, `http://`,
//! `ssh://`, `git://` or `file://` URL, an scp-style `user@host:path`, or
//! an absolute path. Anything git could read as an option (a leading
//! `-`), a remote helper (`ext::...`, any `::`) or text with whitespace is
//! refused, so the app can hand it to `git clone` and `git remote add`
//! after `--` without it doing anything but name a repo.

/// How a new channel's folder gets its repo.
#[derive(Debug, Clone, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum ChannelRepoSetup {
    /// Leave the folder as it is: the channel works in it as it always
    /// did.
    #[default]
    None,
    /// Use an existing repo: clone `url` into the folder, link a checkout
    /// with no `origin` to it, use a checkout of it as it is, or point a
    /// checkout of another repo at it (following a rename, or switching
    /// a clean checkout and keeping the old repo as a remote). Without a
    /// URL the folder must already be a checkout, used as it is.
    Existing {
        /// The repo, as [`parse_repo_url`] gave it
        url: Option<String>,
    },
    /// Start a new repo in the folder (`git init`, branch `main`, an
    /// empty first commit), with `origin` set to `origin` when given.
    Init {
        /// The remote to link, as [`parse_repo_url`] gave it
        origin: Option<String>,
    },
}

/// A new channel whose repo the session is setting up, off its event
/// loop, before it makes the channel
/// ([`ChannelCommand::RepoSetups`](super::ChannelCommand::RepoSetups)).
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct ChannelSetupView {
    /// The slug the channel will have
    pub slug: String,
    /// The folder its repo is set up in
    pub folder: String,
}

/// Why the form refuses a repo URL.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, thiserror::Error, serde::Serialize, serde::Deserialize,
)]
pub enum RepoUrlError {
    /// It has a space, tab or line break in it.
    #[error("no spaces in a repo URL")]
    Whitespace,
    /// Git would read it as an option or a remote helper.
    #[error("not a repo URL git takes safely")]
    Unsafe,
    /// It is none of the shapes the form takes.
    #[error("owner/name, a git URL or an absolute path")]
    Shape,
}

/// Schemes taken as they are.
const SCHEMES: [&str; 5] = ["https://", "http://", "ssh://", "git://", "file://"];

/// The repo `text` names, ready for git; `Ok(None)` when it is blank.
///
/// # Errors
/// [`RepoUrlError`] says why `text` names no repo the form takes.
pub fn parse_repo_url(text: &str) -> Result<Option<String>, RepoUrlError> {
    let text = text.trim();
    if text.is_empty() {
        return Ok(None);
    }
    if text.chars().any(char::is_whitespace) {
        return Err(RepoUrlError::Whitespace);
    }
    if text.starts_with('-') || text.contains("::") {
        return Err(RepoUrlError::Unsafe);
    }
    if let Some(scheme) = SCHEMES
        .iter()
        .find(|scheme| starts_with_ignore_case(text, scheme))
    {
        return (text.len() > scheme.len())
            .then(|| Some(text.to_string()))
            .ok_or(RepoUrlError::Shape);
    }
    if text.starts_with('/') {
        return Ok(Some(text.to_string()));
    }
    if let Some(url) = github_shorthand(text) {
        return Ok(Some(url));
    }
    if is_scp_like(text) {
        return Ok(Some(text.to_string()));
    }
    Err(RepoUrlError::Shape)
}

fn starts_with_ignore_case(text: &str, prefix: &str) -> bool {
    text.get(..prefix.len())
        .is_some_and(|start| start.eq_ignore_ascii_case(prefix))
}

/// `owner/name` as a GitHub https URL.
fn github_shorthand(text: &str) -> Option<String> {
    let (owner, name) = text.split_once('/')?;
    let name = name.strip_suffix(".git").unwrap_or(name);
    let part = |part: &str| {
        !part.is_empty()
            && !matches!(part, "." | "..")
            && part
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.'))
    };
    (part(owner) && part(name)).then(|| format!("https://github.com/{owner}/{name}.git"))
}

/// `user@host:path`, as git reads an scp-style address: a `:` before any
/// `/`, with a host before it and a path after it.
fn is_scp_like(text: &str) -> bool {
    let Some((host, path)) = text.split_once(':') else {
        return false;
    };
    let host = host.rsplit_once('@').map_or(host, |(_, host)| host);
    !host.is_empty() && !host.contains('/') && !path.is_empty()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn repo_urls_are_expanded_kept_or_refused() {
        for (text, parsed) in [
            ("", Ok(None)),
            ("   ", Ok(None)),
            (
                "acme/site",
                Ok(Some("https://github.com/acme/site.git".to_string())),
            ),
            (
                " acme/site.git ",
                Ok(Some("https://github.com/acme/site.git".to_string())),
            ),
            (
                "https://github.com/acme/site",
                Ok(Some("https://github.com/acme/site".to_string())),
            ),
            (
                "git@github.com:acme/site.git",
                Ok(Some("git@github.com:acme/site.git".to_string())),
            ),
            (
                "ssh://git@host/srv/repo",
                Ok(Some("ssh://git@host/srv/repo".to_string())),
            ),
            (
                "file:///tmp/remote.git",
                Ok(Some("file:///tmp/remote.git".to_string())),
            ),
            ("/srv/git/site", Ok(Some("/srv/git/site".to_string()))),
            ("https://", Err(RepoUrlError::Shape)),
            ("site", Err(RepoUrlError::Shape)),
            ("acme/", Err(RepoUrlError::Shape)),
            ("../site", Err(RepoUrlError::Shape)),
            ("a/b/c", Err(RepoUrlError::Shape)),
            ("acme /site", Err(RepoUrlError::Whitespace)),
            ("--upload-pack=x", Err(RepoUrlError::Unsafe)),
            ("ext::sh -c x", Err(RepoUrlError::Whitespace)),
            ("ext::x", Err(RepoUrlError::Unsafe)),
        ] {
            assert_eq!(parse_repo_url(text), parsed, "{text:?}");
        }
    }
}
