//! What a hub sends the build provider to have its own source tree built
//! (`docs/aura-in-the-cloud.md` P2): the commit, a bundle of the commits
//! origin lacks, and the uncommitted changes as a delta, all relative to
//! the repository's top, which is where the provider applies them.
//!
//! ## Invariants
//!
//! - The delta is [`super::collect`] and [`super::pack`] over the whole
//!   repository, so the same denied files (`.env` files, `target/`,
//!   `.git/` and the rest) are never sent.
//! - A tree whose changes hold a file with a secret-looking name
//!   ([`super::is_secret_name`]: private keys, `.netrc`, `*.pem` and the
//!   like) sends nothing: [`request_source`] fails naming those files, so
//!   the tree is built here. Committed files go as history, as they would
//!   to origin.
//! - A bundle is made only when origin's branches don't hold `HEAD`, and
//!   only of the commits since its merge base with origin's `target`.
//! - Blocking: call it from `spawn_blocking`.

use std::path::{Path, PathBuf};

use super::{bundle_since_rev, collect, git, is_secret_name, pack, repo_error, Delta};
use crate::error::CloudResult;

/// Secret-looking paths an error names before saying how many more.
const SECRETS_NAMED: usize = 3;

/// A source tree as the build provider gets it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RequestSource {
    /// `HEAD`'s commit
    pub head: String,
    /// The tree's folder from the repository's top, without a trailing `/`
    pub dir: String,
    /// The uncommitted changes, packed; `None` for a clean repository
    pub delta: Option<Vec<u8>>,
    /// The commits origin lacks, with `HEAD` as the bundle's ref; `None`
    /// when origin holds `HEAD`
    pub bundle: Option<Vec<u8>>,
}

/// The repository's top, from `project` inside it.
fn toplevel(project: &Path) -> CloudResult<PathBuf> {
    Ok(PathBuf::from(
        git(project, &["rev-parse", "--show-toplevel"])?.trim(),
    ))
}

/// Refuse `changes` when a file it writes has a secret-looking name.
fn refuse_secrets(project: &Path, changes: &Delta) -> CloudResult<()> {
    let secrets: Vec<&PathBuf> = changes
        .files
        .iter()
        .filter(|path| is_secret_name(path))
        .collect();
    if secrets.is_empty() {
        return Ok(());
    }
    let mut named = secrets
        .iter()
        .take(SECRETS_NAMED)
        .map(|path| path.display().to_string())
        .collect::<Vec<_>>()
        .join(", ");
    let more = secrets.len().saturating_sub(SECRETS_NAMED);
    if more > 0 {
        named = format!("{named} and {more} more");
    }
    Err(repo_error(
        project,
        format!(
            "the source tree changes {named}, which look like secrets; they are never sent to \
             the build provider, so this tree is built here"
        ),
    ))
}

/// `project`'s tree as the provider gets it; `target` is the branch on
/// origin a bundle's commits are counted from.
///
/// # Errors
/// When git fails, the delta or bundle is too large, or the uncommitted
/// changes hold a file with a secret-looking name.
pub fn request_source(project: &Path, target: &str) -> CloudResult<RequestSource> {
    let top = toplevel(project)?;
    let head = git(&top, &["rev-parse", "HEAD"])?.trim().to_string();
    let dir = git(project, &["rev-parse", "--show-prefix"])?
        .trim()
        .trim_end_matches('/')
        .to_string();
    let on_origin = !git(&top, &["branch", "-r", "--contains", &head])?
        .trim()
        .is_empty();
    let bundle = if on_origin {
        None
    } else {
        let base = git(
            &top,
            &[
                "merge-base",
                &head,
                &format!("refs/remotes/origin/{target}"),
            ],
        )?;
        bundle_since_rev(&top, "HEAD", base.trim())?
    };
    let changes = collect(&top, &head)?;
    refuse_secrets(project, &changes)?;
    let delta = if changes.is_empty() {
        None
    } else {
        Some(pack(&top, &changes)?)
    };
    Ok(RequestSource {
        head,
        dir,
        delta,
        bundle,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_git::git as run;

    /// An origin with one commit, and a clone of it with a `proj` folder.
    fn clone() -> (tempfile::TempDir, PathBuf) {
        let top = tempfile::tempdir().expect("tempdir");
        let origin = top.path().join("origin");
        std::fs::create_dir_all(origin.join("proj")).expect("mkdir");
        std::fs::write(origin.join("proj/a.txt"), "a").expect("write");
        run(&origin, &["init", "-q"]);
        run(&origin, &["add", "."]);
        run(&origin, &["commit", "-qm", "first"]);
        run(
            top.path(),
            &["clone", "-q", &origin.display().to_string(), "hub"],
        );
        let hub = top.path().join("hub");
        (top, hub)
    }

    #[test]
    fn a_clean_tree_on_origin_sends_its_commit_alone() {
        let (_top, hub) = clone();
        let source = request_source(&hub.join("proj"), "main").expect("source");
        assert_eq!(source.dir, "proj");
        assert_eq!(source.head.len(), 40);
        assert_eq!(source.delta, None);
        assert_eq!(source.bundle, None);
    }

    #[test]
    fn local_commits_come_as_a_bundle_and_changes_as_a_delta_from_the_top() {
        let (_top, hub) = clone();
        std::fs::write(hub.join("proj/a.txt"), "committed here").expect("write");
        run(&hub, &["commit", "-qam", "local"]);
        std::fs::write(hub.join("b.txt"), "not committed").expect("write");
        std::fs::write(hub.join(".env"), "SECRET=1").expect("write");
        let source = request_source(&hub.join("proj"), "main").expect("source");
        assert!(source.bundle.is_some(), "origin lacks the local commit");
        let changes =
            crate::build_cache::delta_apply::read(&source.delta.expect("a delta")).expect("reads");
        let paths: Vec<_> = changes.files.iter().map(|(p, _)| p.clone()).collect();
        assert_eq!(paths, [PathBuf::from("b.txt")], "never the .env");
    }

    #[test]
    fn a_tree_changing_a_secret_looking_file_is_refused_naming_it() {
        for secret in ["deploy/id_rsa", "prod.pem"] {
            let (_top, hub) = clone();
            let path = hub.join(secret);
            std::fs::create_dir_all(path.parent().expect("parent")).expect("mkdir");
            std::fs::write(&path, "PRIVATE KEY").expect("write");
            let err = request_source(&hub.join("proj"), "main")
                .expect_err(secret)
                .to_string();
            assert!(err.contains(secret), "{secret}: {err}");
            assert!(err.contains("look like secrets"), "{secret}: {err}");
        }
    }

    #[test]
    fn public_keys_and_source_named_secrets_are_sent() {
        let (_top, hub) = clone();
        std::fs::write(hub.join("id_rsa.pub"), "ssh-rsa AAAA").expect("write");
        std::fs::write(hub.join("proj/secrets.rs"), "pub fn load() {}").expect("write");
        let source = request_source(&hub.join("proj"), "main").expect("source");
        let changes =
            crate::build_cache::delta_apply::read(&source.delta.expect("a delta")).expect("reads");
        let paths: Vec<_> = changes.files.iter().map(|(p, _)| p.clone()).collect();
        assert_eq!(
            paths,
            [
                PathBuf::from("id_rsa.pub"),
                PathBuf::from("proj/secrets.rs")
            ]
        );
    }
}
