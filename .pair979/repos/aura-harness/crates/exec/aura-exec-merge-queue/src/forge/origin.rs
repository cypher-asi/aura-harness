//! Which repo a clone is a clone of: its `origin`, normalized, so two
//! separate clones of one repo (each with a common git dir of its own)
//! are known as one repo and share its one queue and cloud runner.
//!
//! - A GitHub remote, in any of its forms, is `github.com/<owner>/<name>`,
//!   lowercased: GitHub names don't care about case.
//! - Another host is the host, lowercased, and the path, without
//!   credentials, a port, `.git` or a trailing `/`.
//! - A local path (or `file://` URL) is its canonical path, a relative
//!   one taken from the repo's top.

use std::path::Path;

use super::RepoSlug;

/// The key of the repo whose `origin` is `url`, as read in the repo at
/// `top`.
#[must_use]
pub fn origin_key_of(url: &str, top: &Path) -> String {
    let url = url.trim();
    if let Some(slug) = RepoSlug::from_remote_url(url) {
        return format!("github.com/{slug}").to_ascii_lowercase();
    }
    if let Some(path) = url.strip_prefix("file://") {
        return local_key(path, top);
    }
    if let Some((_, rest)) = url.split_once("://") {
        let (host, path) = rest.split_once('/').unwrap_or((rest, ""));
        return host_key(host, path);
    }
    match url.split_once(':') {
        // `user@host:path`, scp's form; not a path holding a colon, nor
        // a Windows drive (`C:\repo`).
        Some((host, path)) if !host.contains('/') && host.len() > 1 => host_key(host, path),
        _ => local_key(url, top),
    }
}

/// The key of the repo at `top`: of its `origin` ([`origin_key_of`]).
/// `None` when it has no `origin`.
pub async fn origin_key(top: &Path) -> Option<String> {
    let url = crate::git::ok(top, &["remote", "get-url", "origin"], crate::GIT_TIMEOUT)
        .await
        .ok()?;
    (!url.trim().is_empty()).then(|| origin_key_of(&url, top))
}

fn host_key(host: &str, path: &str) -> String {
    let host = host.rsplit_once('@').map_or(host, |(_, host)| host);
    let host = host.split_once(':').map_or(host, |(host, _)| host);
    let path = path.trim_matches('/');
    let path = path.strip_suffix(".git").unwrap_or(path);
    format!("{}/{path}", host.to_ascii_lowercase())
}

fn local_key(path: &str, top: &Path) -> String {
    let path = Path::new(path);
    let path = if path.is_absolute() {
        path.to_path_buf()
    } else {
        top.join(path)
    };
    path.canonicalize()
        .unwrap_or(path)
        .to_string_lossy()
        .trim_end_matches('/')
        .to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_form_of_a_remote_has_one_key() {
        let top = Path::new("/nowhere/repo");
        let cases = [
            (
                "https://github.com/Cypher-ASI/Aura-Harness.git",
                "github.com/cypher-asi/aura-harness",
            ),
            (
                "https://github.com/cypher-asi/aura-harness",
                "github.com/cypher-asi/aura-harness",
            ),
            (
                "https://x-access-token:t@github.com/cypher-asi/aura-harness/",
                "github.com/cypher-asi/aura-harness",
            ),
            (
                "git@github.com:cypher-asi/aura-harness.git",
                "github.com/cypher-asi/aura-harness",
            ),
            (
                "ssh://git@github.com/cypher-asi/aura-harness",
                "github.com/cypher-asi/aura-harness",
            ),
            (
                "https://GitLab.com/group/sub/proj.git",
                "gitlab.com/group/sub/proj",
            ),
            (
                "ssh://git@gitlab.com:2222/group/proj.git/",
                "gitlab.com/group/proj",
            ),
            ("git@example.org:team/proj.git", "example.org/team/proj"),
            ("/nowhere/origin.git", "/nowhere/origin.git"),
            ("file:///nowhere/origin.git", "/nowhere/origin.git"),
            ("../origin.git", "/nowhere/repo/../origin.git"),
        ];
        for (url, key) in cases {
            assert_eq!(origin_key_of(url, top), key, "{url}");
        }
    }

    #[test]
    fn a_local_origin_is_its_canonical_path() {
        let dir = tempfile::tempdir().unwrap();
        let origin = dir.path().join("origin.git");
        let top = dir.path().join("clone");
        std::fs::create_dir_all(&origin).unwrap();
        std::fs::create_dir_all(&top).unwrap();
        let canonical = origin.canonicalize().unwrap();
        let want = canonical.to_string_lossy().into_owned();
        assert_eq!(origin_key_of("../origin.git", &top), want);
        assert_eq!(origin_key_of(&origin.to_string_lossy(), &top), want);
        assert_eq!(origin_key_of(&format!("{}/", origin.display()), &top), want);
    }
}
