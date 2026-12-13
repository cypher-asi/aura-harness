//! The fake forge's rules for commit statuses, as GitHub's: a status only
//! on a commit origin has (when strict), none at all for a token without
//! the Commit statuses permission, and origin's branches as they were
//! when each status was set, for a test to tell what was pushed first.

#![allow(clippy::unwrap_used)]

use aura_exec_merge_queue::forge::ForgeError;
use std::collections::HashMap;
use std::path::Path;
use std::process::Command;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;

/// Origin's branches, by name, at their tips.
pub type Branches = HashMap<String, String>;

#[derive(Default)]
pub struct StatusRules {
    /// Refuse a status on a commit origin lacks, as GitHub does; off by
    /// default, as most tests don't stage what they mark
    pub strict: AtomicBool,
    /// Refuse every status, as GitHub does for a token without Commit
    /// statuses (write)
    pub refused: AtomicBool,
    /// Each commit a status was set on, with origin's branches then
    pub seen: Mutex<Vec<(String, Branches)>>,
}

impl StatusRules {
    /// Whether a status may be set on `sha` of `origin`; kept with
    /// origin's branches when it may.
    pub fn allow(&self, origin: &Path, sha: &str) -> Result<(), ForgeError> {
        if self.refused.load(Ordering::SeqCst) {
            return Err(ForgeError::Failed(
                "HTTP 403: Resource not accessible by integration".to_string(),
            ));
        }
        if self.strict.load(Ordering::SeqCst) && !has_commit(origin, sha) {
            return Err(ForgeError::Failed(format!(
                "HTTP 422: No commit found for SHA: {sha}"
            )));
        }
        let branches = branches(origin);
        self.seen.lock().unwrap().push((sha.to_string(), branches));
        Ok(())
    }

    /// Origin's branches when a status was first set on `sha`.
    pub fn branches_when(&self, sha: &str) -> Option<Branches> {
        let seen = self.seen.lock().unwrap();
        seen.iter()
            .find(|(on, _)| on == sha)
            .map(|(_, branches)| branches.clone())
    }
}

fn has_commit(origin: &Path, sha: &str) -> bool {
    Command::new("git")
        .args(["cat-file", "-e", &format!("{sha}^{{commit}}")])
        .current_dir(origin)
        .status()
        .is_ok_and(|status| status.success())
}

fn branches(origin: &Path) -> Branches {
    let out = Command::new("git")
        .args([
            "for-each-ref",
            "--format=%(refname:strip=2) %(objectname)",
            "refs/heads",
        ])
        .current_dir(origin)
        .output()
        .unwrap();
    String::from_utf8_lossy(&out.stdout)
        .lines()
        .filter_map(|line| line.split_once(' '))
        .map(|(name, sha)| (name.to_string(), sha.to_string()))
        .collect()
}
