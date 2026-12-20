//! Where a task's branch starts in a workspace without `origin`.
//!
//! A managed cloud machine's workspace is seeded from a git bundle: it
//! has no remote and no branch but the agent's own, so there is no local
//! target to start from either. A new task there starts at the newest
//! target the machine knows: the one its hub sent last
//! ([`crate::git_tool::target_home`]), else the commit the hub seeded.
//! The hub publishes the branch when it ships
//! ([`crate::git_tool::relay`]).

use std::path::Path;
use std::time::Duration;

use super::{spawn_git, GitToolError, StartPoint};
use crate::git_tool::target_home::{target_ref, SEEDED_REF as HUB_HEAD_REF};

/// The local `target`; when the workspace has none, `target` as its hub
/// sent it last, else the commit the hub seeded.
pub(super) async fn start_without_origin(
    workspace: &Path,
    target: &str,
    timeout: Duration,
) -> Result<StartPoint, GitToolError> {
    let local = format!("refs/heads/{target}^{{commit}}");
    let seeded = format!("{HUB_HEAD_REF}^{{commit}}");
    let has = |rev: String| async move {
        let args = ["--verify", "--quiet", rev.as_str()];
        spawn_git(workspace, "rev-parse", &args, timeout, "rev-parse")
            .await
            .map(|out| out.status.success())
    };
    if has(local).await? {
        return Ok(StartPoint {
            rev: target.to_string(),
            from: target.to_string(),
        });
    }
    let sent = target_ref(target);
    if has(format!("{sent}^{{commit}}")).await? {
        return Ok(StartPoint {
            rev: sent,
            from: format!("{target} as the hub sent it (no origin here)"),
        });
    }
    if has(seeded).await? {
        return Ok(StartPoint {
            rev: HUB_HEAD_REF.to_string(),
            from: format!("the commit the hub seeded (no origin and no {target} here)"),
        });
    }
    Ok(StartPoint {
        rev: target.to_string(),
        from: target.to_string(),
    })
}
