//! Whether the cloud build was already made from the source tree as it
//! is now, so the hub need not build it again.
//!
//! The hub's executable changes whenever the app is rebuilt, which makes
//! a cloud build look stale by its time alone (`cloud_build::stale`)
//! though nothing it is made from changed. `scripts/build-cloud-binary.sh`
//! therefore writes the commit it built from next to the build
//! ([`stamp_path`]) when the repository was clean before and after the
//! build. [`up_to_date`] reads it back.
//!
//! ## Invariants
//!
//! - A build counts as up to date only when the stamp names the commit
//!   the repository's `HEAD` is at, the whole repository is clean
//!   (untracked files included), and the stamp is not older than the
//!   build. Anything else, a failing or slow `git` included, is not up
//!   to date: the hub builds as before.
//! - Whatever replaces the build without the script (adopting the
//!   runner's) removes the stamp or leaves it older than the build.
//! - A build a base image refused is rebuilt whatever its stamp says.

use std::path::{Path, PathBuf};
use std::time::Duration;

/// Longest the read of the source tree may take.
const READ_TIMEOUT: Duration = Duration::from_secs(30);

/// Where the build at `out` names the commit it was built from.
#[must_use]
pub(super) fn stamp_path(out: &Path) -> PathBuf {
    let mut name = out.file_name().unwrap_or_default().to_os_string();
    name.push(".source");
    out.with_file_name(name)
}

/// Whether the build at `out` was made from the source tree of `script`
/// as it is now.
pub(super) async fn up_to_date(script: &Path, out: &Path) -> bool {
    let (script, out) = (script.to_path_buf(), out.to_path_buf());
    let read = tokio::task::spawn_blocking(move || built_from_head(&script, &out));
    matches!(tokio::time::timeout(READ_TIMEOUT, read).await, Ok(Ok(true)))
}

/// [`up_to_date`]. Blocking.
fn built_from_head(script: &Path, out: &Path) -> bool {
    let Some(built_from) = stamped_commit(out) else {
        return false;
    };
    let Some(root) = script.parent().and_then(Path::parent) else {
        return false;
    };
    match crate::delta::clean_repo_head(root) {
        Ok(head) => head.is_some_and(|head| head == built_from),
        Err(error) => {
            tracing::debug!(%error, "could not read the cloud build's source tree");
            false
        }
    }
}

/// The commit the stamp of the build at `out` names, when the stamp is
/// not older than the build.
fn stamped_commit(out: &Path) -> Option<String> {
    let stamp = stamp_path(out);
    let written = std::fs::metadata(&stamp).ok()?.modified().ok()?;
    let built = std::fs::metadata(out).ok()?.modified().ok()?;
    if written < built {
        return None;
    }
    let commit = std::fs::read_to_string(&stamp).ok()?.trim().to_string();
    let is_commit = commit.len() == 40 && commit.bytes().all(|byte| byte.is_ascii_hexdigit());
    is_commit.then_some(commit)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_git::git;

    /// A clean repository with a build script, and its `HEAD`.
    fn source_tree() -> (tempfile::TempDir, PathBuf, String) {
        let dir = tempfile::tempdir().unwrap_or_else(|e| panic!("{e}"));
        git(dir.path(), &["init", "-q"]);
        git(dir.path(), &["config", "user.email", "t@t"]);
        git(dir.path(), &["config", "user.name", "t"]);
        let script = dir.path().join("scripts/build.sh");
        std::fs::create_dir_all(dir.path().join("scripts")).unwrap_or_else(|e| panic!("{e}"));
        std::fs::write(&script, "true\n").unwrap_or_else(|e| panic!("{e}"));
        git(dir.path(), &["add", "-A"]);
        git(dir.path(), &["commit", "-q", "-m", "start"]);
        let head = crate::delta::head_commit(dir.path()).unwrap_or_else(|e| panic!("{e}"));
        (dir, script, head)
    }

    /// A build outside the tree, stamped with `commit`.
    fn build(commit: &str) -> (tempfile::TempDir, PathBuf) {
        let dir = tempfile::tempdir().unwrap_or_else(|e| panic!("{e}"));
        let out = dir.path().join("aura");
        std::fs::write(&out, b"aura").unwrap_or_else(|e| panic!("{e}"));
        std::fs::write(stamp_path(&out), format!("{commit}\n")).unwrap_or_else(|e| panic!("{e}"));
        (dir, out)
    }

    #[test]
    fn the_stamp_sits_next_to_the_build() {
        assert_eq!(
            stamp_path(Path::new("/h/bin/aura")),
            Path::new("/h/bin/aura.source")
        );
    }

    #[tokio::test]
    async fn a_build_stamped_with_the_clean_trees_head_is_up_to_date() {
        let (_tree, script, head) = source_tree();
        let (_home, out) = build(&head);
        assert!(up_to_date(&script, &out).await);
    }

    #[tokio::test]
    async fn a_build_from_another_commit_or_without_a_stamp_is_not() {
        let (_tree, script, head) = source_tree();
        let (_home, out) = build(&"0".repeat(40));
        assert!(!up_to_date(&script, &out).await, "another commit");
        std::fs::write(stamp_path(&out), "not a commit").unwrap_or_else(|e| panic!("{e}"));
        assert!(!up_to_date(&script, &out).await, "no commit in it");
        std::fs::remove_file(stamp_path(&out)).unwrap_or_else(|e| panic!("{e}"));
        assert!(!up_to_date(&script, &out).await, "no stamp");
        let _ = head;
    }

    #[tokio::test]
    async fn a_tree_with_uncommitted_changes_is_built_again() {
        let (tree, script, head) = source_tree();
        let (_home, out) = build(&head);
        std::fs::write(tree.path().join("new.rs"), "fn new() {}").unwrap_or_else(|e| panic!("{e}"));
        assert!(!up_to_date(&script, &out).await);
    }

    #[tokio::test]
    async fn a_build_replaced_after_its_stamp_is_not_up_to_date() {
        let (_tree, script, head) = source_tree();
        let (_home, out) = build(&head);
        let stamp = std::fs::File::options()
            .write(true)
            .open(stamp_path(&out))
            .unwrap_or_else(|e| panic!("{e}"));
        let earlier = std::time::SystemTime::now() - Duration::from_secs(3600);
        stamp
            .set_modified(earlier)
            .unwrap_or_else(|e| panic!("{e}"));
        assert!(!up_to_date(&script, &out).await);
    }

    #[tokio::test]
    async fn a_source_tree_that_is_no_repository_is_not_up_to_date() {
        let dir = tempfile::tempdir().unwrap_or_else(|e| panic!("{e}"));
        let script = dir.path().join("scripts/build.sh");
        let (_home, out) = build(&"a".repeat(40));
        assert!(!up_to_date(&script, &out).await);
    }
}
