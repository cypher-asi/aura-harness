//! Untracked task records can travel across a checkout. Once tracked,
//! changes to them are work just like changes to any other tracked file.

use std::path::Path;
use std::time::Duration;

use super::super::commit::EXCLUDE_PLANS_ANYWHERE;
use super::{git_ok, GitToolError};

pub(super) async fn refuse_unsaved_work(
    workspace: &Path,
    timeout: Duration,
) -> Result<(), GitToolError> {
    // Ask for individual, NUL-delimited paths: a record can share an
    // untracked directory with user work, and filenames can contain LF.
    // Without rename detection every status entry has exactly one path.
    let status = git_ok(
        workspace,
        "status",
        &[
            "--porcelain=v1",
            "-z",
            "--no-renames",
            "--untracked-files=all",
            "--",
            ".",
            EXCLUDE_PLANS_ANYWHERE,
        ],
        timeout,
    )
    .await?;
    let files: Vec<_> = status
        .split_terminator('\0')
        .filter(|entry| !entry.strip_prefix("?? ").is_some_and(is_task_record))
        .take(10)
        .collect();
    if files.is_empty() {
        return Ok(());
    }
    Err(GitToolError::WorkLeftBehind(format!(
        "uncommitted changes in {}; ship them (git_ship) or commit them first",
        files.join(", ")
    )))
}

fn is_task_record(path: &str) -> bool {
    let Some((parent, file)) = path.rsplit_once('/') else {
        return false;
    };
    file.ends_with(".json") && (parent == ".aura/tasks" || parent.ends_with("/.aura/tasks"))
}
