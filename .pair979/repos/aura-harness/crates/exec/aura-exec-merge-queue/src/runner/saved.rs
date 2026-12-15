//! A runner's spec kept on its machine's disk, so the node starts the
//! runner again on its own after a reboot, a crash or a wake
//! (`docs/merge-queue-roadmap.md`, work item 4).
//!
//! ## Invariants
//!
//! - A save replaces the file whole (written aside, then renamed): a crash
//!   mid-save leaves the previous spec or the new one, never half of one.
//! - A missing file is no spec; a file that doesn't read as one is an
//!   error, not a silent "no spec", so a broken save is seen in the log.

use super::RunnerSpec;
use crate::error::QueueError;
use std::path::Path;

impl RunnerSpec {
    /// Keep this spec at `path`, replacing what was there.
    ///
    /// # Errors
    /// The file or its folder can't be written.
    pub async fn save(&self, path: &Path) -> Result<(), QueueError> {
        let bytes =
            serde_json::to_vec_pretty(self).map_err(|e| QueueError::Corrupt(e.to_string()))?;
        if let Some(dir) = path.parent() {
            tokio::fs::create_dir_all(dir)
                .await
                .map_err(|e| QueueError::io(dir, e))?;
        }
        let aside = path.with_extension("json.tmp");
        tokio::fs::write(&aside, bytes)
            .await
            .map_err(|e| QueueError::io(&aside, e))?;
        tokio::fs::rename(&aside, path)
            .await
            .map_err(|e| QueueError::io(path, e))
    }

    /// The spec kept at `path`; `None` when none is.
    ///
    /// # Errors
    /// The file can't be read, or doesn't hold a spec.
    pub async fn load(path: &Path) -> Result<Option<Self>, QueueError> {
        let bytes = match tokio::fs::read(path).await {
            Ok(bytes) => bytes,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
            Err(e) => return Err(QueueError::io(path, e)),
        };
        serde_json::from_slice(&bytes)
            .map(Some)
            .map_err(|e| QueueError::Corrupt(format!("{}: {e}", path.display())))
    }

    /// Drop the spec kept at `path`; none there is fine.
    ///
    /// # Errors
    /// The file is there and can't be removed.
    pub async fn forget(path: &Path) -> Result<(), QueueError> {
        match tokio::fs::remove_file(path).await {
            Ok(()) => Ok(()),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
            Err(e) => Err(QueueError::io(path, e)),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn spec() -> RunnerSpec {
        RunnerSpec {
            repository_id: None,
            repo: "/home/boxd/aura-queue/ab/repo".into(),
            work: "/home/boxd/aura-queue/ab/work".into(),
            remote: "origin".into(),
            owner: "runner:aura-queue-ab".into(),
            checks: super::super::CheckConfinement::Jail,
        }
    }

    #[tokio::test]
    async fn a_saved_spec_loads_back_as_it_was() {
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join("nested").join("merge-queue-runner.json");
        spec().save(&path).await.expect("save");
        assert_eq!(RunnerSpec::load(&path).await.expect("load"), Some(spec()));

        let mut other = spec();
        other.owner = "runner:elsewhere".into();
        other.save(&path).await.expect("save again");
        assert_eq!(RunnerSpec::load(&path).await.expect("load"), Some(other));
        assert!(!path.with_extension("json.tmp").exists(), "nothing aside");
    }

    /// A spec kept before the jail, or sent by a hub from before it, says
    /// nothing of its checks: they run in the jail. Only a hub that says
    /// so runs them unconfined.
    #[test]
    fn a_spec_without_its_checks_place_jails_them() {
        let legacy = r#"{"repo": "/r", "work": "/w", "remote": "origin", "owner": "runner:x"}"#;
        let spec: RunnerSpec = serde_json::from_str(legacy).expect("legacy spec");
        assert_eq!(spec.checks, super::super::CheckConfinement::Jail);
        assert!(spec.checks.jail().is_some());
        let unconfined = r#"{"repo": "/r", "work": "/w", "remote": "origin", "owner": "runner:x", "checks": "unconfined"}"#;
        let spec: RunnerSpec = serde_json::from_str(unconfined).expect("unconfined spec");
        assert!(spec.checks.jail().is_none());
    }

    #[tokio::test]
    async fn no_file_is_no_spec() {
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join("merge-queue-runner.json");
        assert_eq!(RunnerSpec::load(&path).await.expect("load"), None);
    }

    #[tokio::test]
    async fn a_file_that_is_no_spec_is_an_error() {
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join("merge-queue-runner.json");
        std::fs::write(&path, "{\"repo\": 3").expect("write");
        let loaded = RunnerSpec::load(&path).await;
        assert!(matches!(loaded, Err(QueueError::Corrupt(_))), "{loaded:?}");
    }

    #[tokio::test]
    async fn a_forgotten_spec_is_gone_and_forgetting_none_is_fine() {
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join("merge-queue-runner.json");
        RunnerSpec::forget(&path).await.expect("nothing to forget");
        spec().save(&path).await.expect("save");
        RunnerSpec::forget(&path).await.expect("forget");
        assert_eq!(RunnerSpec::load(&path).await.expect("load"), None);
    }
}
