//! A clean ship with no branch changes to land.

use super::*;

/// Check before follow-up branch creation, pre-ship CI, or a push. No new
/// commit alone is insufficient: a previous turn may have committed work.
pub(super) async fn already_finished(
    workspace: &Path,
    branch: &str,
    request: &ShipRequest<'_>,
) -> Result<Option<Shipped>, GitToolError> {
    let status = spawn_git(
        workspace,
        "status",
        &["--porcelain", "--untracked-files=normal"],
        request.timeout,
        "status",
    )
    .await?;
    if !status.status.success() || !status.stdout.is_empty() {
        return Ok(None);
    }
    let remote = match remote_url(workspace, request.timeout).await {
        Ok(_) => Some("origin".to_owned()),
        Err(GitToolError::NoOrigin) => None,
        Err(e) => return Err(e),
    };
    let push = QueuedPush {
        branch: branch.to_owned(),
        head: head_commit(workspace, request.timeout).await?,
        remote,
    };
    Ok(
        aura_exec_merge_queue::scan::branches::holds_push(workspace, request.target, &push)
            .await
            .then(|| Shipped {
                clean_noop: true,
                commit: None,
                pulled: "already integrated".into(),
                branch: push.branch,
                head: push.head,
                pushed: None,
                published: None,
                preship: None,
            }),
    )
}
