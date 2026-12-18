//! Managed inspection stays local. Only the trusted host broker may contact
//! a remote; its single-operation socket is never passed to workspace Git.
#[cfg(unix)]
mod broker;
use super::{managed_root, patch::workspace_git, AgentId, RouterState, GIT_TIMEOUT};
use aura_engine_cloud::work_recovery::{WorkReply, WorkRequest, MAX_REPLY};
use aura_exec_tools::git_tool::checkpoint;
use axum::{extract::State, http::StatusCode, response::IntoResponse, Json};
use std::{path::Path, process::Stdio};
use tokio::io::AsyncReadExt;

type Result<T> = std::result::Result<T, (StatusCode, &'static str)>;
const UNREADABLE: (StatusCode, &str) = (StatusCode::CONFLICT, "workspace could not be inspected");
const NO_ACCESS: (StatusCode, &str) = (
    StatusCode::PRECONDITION_FAILED,
    "managed repository recovery access unavailable or unverified",
);

pub(in crate::gateway) async fn work_handler(
    State(state): State<RouterState>,
    #[cfg(test)] broker: Option<axum::Extension<std::path::PathBuf>>,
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
    let node = state.cloud.node_id().ok_or(NO_ACCESS)?;
    #[cfg(not(test))]
    let socket = Path::new("/run/aura/recovery.sock");
    // Admission tests must never reach a live broker on the test host.
    #[cfg(test)]
    let socket = broker
        .as_ref()
        .map_or(Path::new("/dev/null/recovery.sock"), |path| {
            path.0.as_path()
        });
    let reply = operate(&root, request, &node, socket).await?;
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
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .env("GIT_CONFIG_GLOBAL", "/dev/null")
        .env("GIT_NO_REPLACE_OBJECTS", "1")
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
    node: &str,
    socket: &Path,
) -> Result<WorkReply> {
    verify_root(root).await?;
    // Refuse local programs and conditional configuration before any operation
    // that examines file contents. Never follow config includes on this probe.
    let keys = git(
        root,
        &[
            "config",
            "--local",
            "--no-includes",
            "--name-only",
            "--list",
        ],
    )
    .await?;
    if keys.lines().any(|key| {
        matches!(
            key.split('.').next(),
            Some("filter" | "include" | "includeif" | "diff" | "extensions")
        )
    }) {
        return Err(UNREADABLE);
    }
    if matches!(request, WorkRequest::Inspect { .. }) {
        return inspect(root).await;
    }
    let _lock = lock_repository(root).await?;
    if matches!(request, WorkRequest::Checkpoint {max_mb, ..} if !(1..=1024).contains(&max_mb)) {
        return Err((StatusCode::BAD_REQUEST, "invalid checkpoint size"));
    }
    #[cfg(unix)]
    {
        broker::recover(root, request, node, socket).await
    }
    #[cfg(not(unix))]
    {
        let _ = (node, socket);
        Err(NO_ACCESS)
    }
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

async fn lock_repository(root: &Path) -> Result<super::file_lock::FileLock> {
    let lock = tokio::fs::OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(false)
        .open(root.join(".git/aura-repository.lock"))
        .await
        .map_err(|_| UNREADABLE)?
        .into_std()
        .await;
    super::file_lock::FileLock::try_acquire(lock)
        .map_err(|_| (StatusCode::CONFLICT, "repository busy"))
}
