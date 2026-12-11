//! The build provider (`BLD1`, `docs/aura-in-the-cloud.md` §3 and P2): a
//! boxd machine of its own whose node builds and serves cloud builds for
//! one repo, from a mirror of origin it keeps fetched, instead of the
//! merge queue runner.
//!
//! The hub sets a provider up by writing a [`RunnerSpec`] (its mirror
//! clone, remote and owner) at [`SPEC_FILE`] under [`PROVIDER_HOME`]. The
//! node, which already serves `/v1/builds/*` for a runner's cache, finds
//! that file on its next tick and runs the same publisher over the
//! mirror ([`super::publish::Publisher::provider`]): it fetches origin,
//! builds pending requests (`request.rs`), then each new tip of the
//! target. Its cache sits next to the mirror, as a runner's does.
//!
//! ## Invariants
//!
//! - The spec file holds paths and names only; no credential. The mirror
//!   fetches with the provider's own read-only (`contents: read`) token
//!   as a host-bound boxd secret (`names::repo_read_secret`), which the
//!   claim sets up; never the agents' repository secret.
//! - Builds run in the jail (`jail.rs`), never as the node's user.
//! - A spec whose clone isn't under [`PROVIDER_HOME`] is ignored, so a
//!   file written elsewhere can't point the publisher at another folder.

use std::path::{Path, PathBuf};

use aura_exec_merge_queue::runner::RunnerSpec;

use crate::names::repo_tag;

/// The provider's folder on its machine.
pub const PROVIDER_HOME: &str = "/home/boxd/aura-builds";
/// The spec file in [`PROVIDER_HOME`].
pub const SPEC_FILE: &str = "provider.json";
/// The marker a hub writes in a runner's cache folder when it started a
/// provider for the same repository: while it is fresher than
/// [`PROVIDER_UP_FOR`], the runner builds no tips, the provider does.
pub const PROVIDER_UP: &str = "provider-up";
/// How long a [`PROVIDER_UP`] marker holds: a hub writes it at each
/// start, so a provider that stops being started hands tips back.
pub const PROVIDER_UP_FOR: std::time::Duration = std::time::Duration::from_secs(24 * 60 * 60);

/// Whether the cache at `dir` has a fresh [`PROVIDER_UP`] marker.
#[must_use]
pub fn provider_up(dir: &Path) -> bool {
    std::fs::metadata(dir.join(PROVIDER_UP))
        .and_then(|meta| meta.modified())
        .ok()
        .and_then(|at| at.elapsed().ok())
        .is_some_and(|age| age < PROVIDER_UP_FOR)
}

/// The spec of the provider on `machine` for `repo` (`owner/name`): its
/// mirror at `<PROVIDER_HOME>/<repo tag>/repo`, its cache beside it.
#[must_use]
pub fn provider_spec(machine: &str, repo: &str) -> RunnerSpec {
    let folder = format!("{PROVIDER_HOME}/{}", repo_tag(repo));
    RunnerSpec {
        repository_id: None,
        repo: format!("{folder}/repo").into(),
        work: format!("{folder}/work").into(),
        remote: "origin".to_string(),
        owner: format!("provider:{machine}"),
        checks: aura_exec_merge_queue::runner::CheckConfinement::Jail,
    }
}

/// Where the provider's spec file is.
#[must_use]
pub fn spec_path() -> PathBuf {
    Path::new(PROVIDER_HOME).join(SPEC_FILE)
}

/// The spec at `path`, when it reads and its clone is under `home`.
/// Blocking.
#[must_use]
pub fn read_spec(path: &Path, home: &Path) -> Option<RunnerSpec> {
    let bytes = std::fs::read(path).ok()?;
    let spec = serde_json::from_slice::<RunnerSpec>(&bytes)
        .map_err(|err| tracing::warn!(path = %path.display(), error = %err, "the build provider's spec doesn't read"))
        .ok()?;
    let inside = spec.repo.starts_with(home)
        && spec
            .repo
            .components()
            .all(|part| !matches!(part, std::path::Component::ParentDir));
    if !inside {
        tracing::warn!(path = %path.display(), "the build provider's clone isn't under its home; ignored");
        return None;
    }
    Some(spec)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_provider_keeps_its_mirror_and_cache_under_its_home() {
        let spec = provider_spec("aura-builds-1", "cypher-asi/aura-harness");
        assert!(spec.repo.starts_with(PROVIDER_HOME));
        assert_eq!(spec.owner, "provider:aura-builds-1");
        assert_eq!(
            super::super::cache_dir(&spec),
            spec.repo.parent().expect("parent").join("builds")
        );
    }

    #[test]
    fn a_spec_is_read_only_when_its_clone_is_under_the_home() {
        let dir = tempfile::tempdir().expect("tempdir");
        let home = dir.path().join("home");
        let path = dir.path().join(SPEC_FILE);
        let mut spec = provider_spec("m", "o/r");
        spec.repo = home.join("abcd/repo");
        std::fs::write(&path, serde_json::to_vec(&spec).expect("json")).expect("write");
        assert_eq!(read_spec(&path, &home), Some(spec.clone()));
        spec.repo = dir.path().join("elsewhere/repo");
        std::fs::write(&path, serde_json::to_vec(&spec).expect("json")).expect("write");
        assert_eq!(read_spec(&path, &home), None);
        spec.repo = home.join("../escape/repo");
        std::fs::write(&path, serde_json::to_vec(&spec).expect("json")).expect("write");
        assert_eq!(read_spec(&path, &home), None);
        std::fs::write(&path, b"not json").expect("write");
        assert_eq!(read_spec(&path, &home), None);
        assert_eq!(read_spec(&dir.path().join("none"), &home), None);
    }
}
