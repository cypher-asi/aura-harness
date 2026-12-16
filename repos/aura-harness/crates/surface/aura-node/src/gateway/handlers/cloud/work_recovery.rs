//! Managed work is local to one hosted member. Inspection needs no network;
//! recovery additionally needs a credential-backed claim and matching origin.
//! Current managed placement seeds committed history, not a trusted GitHub
//! origin or a credential. Until provisioning supplies both, recovery is 412.
//! Origin changes by the provisioner must honor the repository refresh lock.
use super::{managed_root, patch::workspace_git, AgentId, RouterState, GIT_TIMEOUT};
use aura_engine_cloud::work_recovery::{WorkReply, WorkRequest, MAX_REPLY};
use aura_exec_tools::git_tool::checkpoint::{self, CheckpointRequest, Report};
use axum::{extract::State, http::StatusCode, response::IntoResponse, Json};
use std::{path::Path, process::Stdio};
use tokio::io::AsyncReadExt;

type Result<T> = std::result::Result<T, (StatusCode, &'static str)>;
const UNREADABLE: (StatusCode, &str) = (StatusCode::CONFLICT, "workspace could not be inspected");
const NO_ORIGIN: (StatusCode, &str) = (
    StatusCode::PRECONDITION_FAILED,
    "recovery requires the claimed origin and repository credentials",
);

pub(in crate::gateway) async fn work_handler(
    State(state): State<RouterState>,
    Json(request): Json<WorkRequest>,
) -> Result<impl IntoResponse> {
    if !state.cloud.enabled() {
        return Err((StatusCode::NOT_FOUND, "not a cloud node"));
    }
    let member = match &request {
        WorkRequest::Inspect { member }
        | WorkRequest::Restore { member }
        | WorkRequest::Checkpoint { member, .. } => member,
    };
    let agent =
        AgentId::from_hex(member).map_err(|_| (StatusCode::BAD_REQUEST, "invalid member"))?;
    if member != &agent.to_hex() || state.cloud.hosted().as_slice() != [agent] {
        return Err((
            StatusCode::FORBIDDEN,
            "workspace not assigned to this member",
        ));
    }
    let root = managed_root(state.cloud.workspace().ok_or(UNREADABLE)?.to_owned()).await;
    let origin = if matches!(request, WorkRequest::Inspect { .. }) {
        None
    } else {
        state.cloud.recovery_origin().await
    };
    let reply = operate(&root, request, origin.as_deref()).await?;
    let body = serde_json::to_vec(&reply).map_err(|_| UNREADABLE)?;
    if body.len() > MAX_REPLY {
        return Err(UNREADABLE);
    }
    Ok(([("content-type", "application/json")], body))
}

/// No caller-selected paths or git arguments. Never return git stderr (it can
/// contain credentials); over-limit output is a failure, not an empty list.
async fn git(root: &Path, args: &[&str]) -> Result<String> {
    let mut child = workspace_git(root)
        .kill_on_drop(true)
        .env("GIT_ALLOW_PROTOCOL", "") // probes must never perform transport
        .args(args)
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|_| UNREADABLE)?;
    tokio::time::timeout(GIT_TIMEOUT, async {
        let mut bytes = Vec::new();
        child
            .stdout
            .take()
            .ok_or(UNREADABLE)?
            .take(MAX_REPLY as u64 + 1)
            .read_to_end(&mut bytes)
            .await
            .map_err(|_| UNREADABLE)?;
        if bytes.len() > MAX_REPLY || !child.wait().await.map_err(|_| UNREADABLE)?.success() {
            return Err(UNREADABLE);
        }
        Ok(String::from_utf8_lossy(&bytes).into_owned())
    })
    .await
    .map_err(|_| {
        (
            StatusCode::GATEWAY_TIMEOUT,
            "workspace inspection timed out",
        )
    })?
}

pub(super) async fn operate(
    root: &Path,
    request: WorkRequest,
    origin: Option<&str>,
) -> Result<WorkReply> {
    verify_root(root).await?;
    if matches!(request, WorkRequest::Inspect { .. }) {
        return inspect(root).await;
    }
    let _lock = verified_origin(root, origin.ok_or(NO_ORIGIN)?).await?;
    let report = match request {
        WorkRequest::Checkpoint { member, max_mb } => {
            if !(1..=1024).contains(&max_mb) {
                return Err((StatusCode::BAD_REQUEST, "invalid checkpoint size"));
            }
            let mut save = CheckpointRequest::new(member);
            save.max_bytes = max_mb * 1024 * 1024;
            checkpoint::checkpoint(root, &save)
                .await
                .map_or_else(Report::Failed, Report::Saved)
        }
        WorkRequest::Restore { member } => {
            // The shared restore tolerates a failed status probe. At this boundary
            // positive evidence of a clean checkout is required before applying.
            let restored = if git(
                root,
                &[
                    "status",
                    "--porcelain",
                    "--untracked-files=all",
                    "--ignore-submodules=none",
                ],
            )
            .await?
            .is_empty()
            {
                checkpoint::restore(root, &member).await
            } else {
                checkpoint::Restore::only(
                    checkpoint::RestoreState::RefusedDirty,
                    "workspace has uncommitted changes",
                )
            };
            Report::Restore(restored)
        }
        WorkRequest::Inspect { .. } => unreachable!(),
    };
    Ok(WorkReply::Recovery { report })
}

async fn verify_root(root: &Path) -> Result<()> {
    // A seeded checkout is a real directory with its own .git, not an
    // enclosing repository, linked worktree, or redirected workspace.
    if tokio::fs::canonicalize(root.join(".git"))
        .await
        .map_err(|_| UNREADABLE)?
        != root.join(".git")
        || !tokio::fs::metadata(root.join(".git"))
            .await
            .is_ok_and(|m| m.is_dir())
    {
        return Err(UNREADABLE);
    }
    let common = git(
        root,
        &["rev-parse", "--path-format=absolute", "--git-common-dir"],
    )
    .await?;
    if Path::new(common.trim_end()) != root.join(".git") {
        return Err(UNREADABLE);
    }
    if git(root, &["rev-parse", "--show-toplevel"])
        .await?
        .trim_end()
        != root.to_str().ok_or(UNREADABLE)?
    {
        return Err(UNREADABLE);
    }
    Ok(())
}

async fn inspect(root: &Path) -> Result<WorkReply> {
    let lines = |text: String| {
        text.lines()
            .take(checkpoint::MAX_LIST)
            .map(str::to_owned)
            .collect()
    };
    Ok(WorkReply::Inspection {
        uncommitted: lines(
            git(
                root,
                &[
                    "status",
                    "--porcelain",
                    "--untracked-files=all",
                    "--ignore-submodules=none",
                ],
            )
            .await?,
        ),
        unpushed: lines(
            git(
                root,
                &[
                    "log",
                    "--oneline",
                    "-50",
                    "HEAD",
                    "--branches",
                    "--not",
                    "--remotes",
                ],
            )
            .await?,
        ),
    })
}

async fn verified_origin(root: &Path, expected: &str) -> Result<std::fs::File> {
    let lock = tokio::fs::OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(false)
        .open(root.join(".git/aura-repository.lock"))
        .await
        .map_err(|_| UNREADABLE)?
        .into_std()
        .await;
    lock.try_lock()
        .map_err(|_| (StatusCode::CONFLICT, "repository busy"))?;
    let fetch = git(root, &["remote", "get-url", "--all", "origin"])
        .await
        .map_err(|_| NO_ORIGIN)?;
    let push = git(root, &["remote", "get-url", "--push", "--all", "origin"])
        .await
        .map_err(|_| NO_ORIGIN)?;
    if fetch != push
        || !fetch
            .strip_suffix('\n')
            .is_some_and(|url| url == expected || Some(url) == expected.strip_suffix(".git"))
    {
        return Err(NO_ORIGIN);
    }
    Ok(lock)
}
