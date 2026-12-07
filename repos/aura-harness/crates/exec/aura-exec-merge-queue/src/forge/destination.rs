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
mod tests {
    use super::*;

    #[test]
    fn same_label_is_not_evidence_against_a_changed_id() {
        assert!(verify_id(42, 43).is_err());
        assert!(verify_id(42, 42).is_ok());
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn resumed_forge_refuses_a_push_override_and_accepts_a_verified_rename() {
        use crate::forge::Forge;
        let dir = tempfile::tempdir().unwrap();
        let top = dir.path();
        let git = |args: &[&str]| {
            assert!(std::process::Command::new("git")
                .current_dir(top)
                .args(args)
                .status()
                .unwrap()
                .success());
        };
        git(&["init", "--quiet"]);
        git(&[
            "remote",
            "add",
            "origin",
            "https://github.com/o/renamed.git",
        ]);
        git(&[
            "remote",
            "set-url",
            "--push",
            "origin",
            "https://github.com/o/other.git",
        ]);
        let gh = top.join("gh");
        let writes = top.join("writes");
        aura_core_types::test_support::write_executable(&gh, &format!(
            "#!/bin/sh\ncase \"$1:$4\" in api:repos/o/renamed) echo 42;; api:repos/o/other) echo 43;; pr:*) cat >/dev/null; echo \"$*\" >> '{}' ;; *) exit 1;; esac\n", writes.display()
        )).unwrap();
        let forge = GhForge::new(RepoSlug::from_remote_url("https://github.com/o/old").unwrap())
            .with_runner_destination(top.to_owned(), "origin".into(), 42)
            .with_program(gh);
        assert!(forge.comment(1, "fixture").await.is_err());
        assert!(!writes.exists());
        git(&[
            "remote",
            "set-url",
            "--push",
            "origin",
            "https://github.com/o/renamed.git",
        ]);
        forge.comment(1, "fixture").await.unwrap();
        assert!(std::fs::read_to_string(writes)
            .unwrap()
            .contains("--repo o/renamed"));
    }

    /// An exclusive refresh wins first. Both names resolve to the *same* ID,
    /// so only resolving the URL under the lock prevents using the stale name.
    #[cfg(target_os = "linux")]
    #[tokio::test]
    async fn concurrent_refresh_routes_the_waiting_write_to_the_new_name() {
        use crate::{forge::Forge, lock::FileLock};
        use std::time::Duration;

        let dir = tempfile::tempdir().unwrap();
        let top = dir.path();
        let git = |args: &[&str]| {
            assert!(std::process::Command::new("git")
                .current_dir(top)
                .args(args)
                .status()
                .unwrap()
                .success());
        };
        let old = "https://github.com/o/old.git";
        git(&["init", "--quiet"]);
        git(&["remote", "add", "origin", old]);
        // This fixture never runs git push. Use explicit push URLs so a
        // developer's global pushInsteadOf rule cannot redirect the probe.
        git(&["remote", "set-url", "--push", "origin", old]);
        let lock = top.join(".git/aura-repository.lock");
        let refresh = FileLock::try_exclusive(&lock).unwrap().unwrap();
        let gh = top.join("gh");
        // Probe the lock from the actual fake gh subprocess at both the ID
        // lookup and the write. Readers may coexist; a refresh may not.
        aura_core_types::test_support::write_executable(
            &gh,
            r#"#!/bin/sh
set -eu
cd "$(dirname "$0")"
flock -sn .git/aura-repository.lock true
if flock -xn .git/aura-repository.lock true; then exit 1; fi
case "$1" in
  api) echo 42 ;;
  pr) cat >/dev/null; echo "$*" > writes ;;
  *) exit 1 ;;
esac
"#,
        )
        .unwrap();
        let forge = GhForge::new(RepoSlug::from_remote_url(old).unwrap())
            .with_runner_destination(top.to_owned(), "origin".into(), 42)
            .with_program(gh);
        let write = forge.comment(1, "fixture");
        tokio::pin!(write);
        assert!(tokio::time::timeout(Duration::from_millis(100), &mut write)
            .await
            .is_err());
        git(&[
            "remote",
            "set-url",
            "origin",
            "https://github.com/o/new.git",
        ]);
        git(&[
            "remote",
            "set-url",
            "--push",
            "origin",
            "https://github.com/o/new.git",
        ]);
        drop(refresh);
        write.await.unwrap();
        assert!(std::fs::read_to_string(top.join("writes"))
            .unwrap()
            .contains("--repo o/new"));
    }

    #[test]
    fn refuses_ambiguous_push_destinations() {
        let good = "https://github.com/o/r.git";
        assert!(push_slug(good).is_ok());
        assert!(push_slug(&format!("{good}\n{good}")).is_err());
        assert!(push_slug("file:///tmp/o/r.git").is_err());
    }
}
