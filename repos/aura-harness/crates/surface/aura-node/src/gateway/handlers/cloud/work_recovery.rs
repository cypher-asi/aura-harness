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
        let saving = matches!(request, WorkRequest::Checkpoint { .. });
        match broker::recover(root, request, node, socket).await {
            Err(refused) if saving && refused == NO_ACCESS => unsaved(root).await,
            reply => reply,
        }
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

/// The refs whose history is known to exist off this machine: every
/// remote-tracking ref, and the commit the checkout was seeded with. A
/// seeded checkout has no remote, so without the seed ref nothing would be
/// excluded and its whole history would read as unpushed. On such a
/// checkout the hub stands in for the remote: the branches it published
/// are noted at `refs/aura/published`, and the target's commits it sent
/// are kept at `refs/aura/target` (`aura_engine_cloud::delta`), so those
/// are excluded with the seed.
///
/// A workspace with neither has no baseline to compare against: that is a
/// failed inspection, never a clean one and never a list of everything.
async fn saved_elsewhere(root: &Path) -> Result<Vec<&'static str>> {
    const HUB_PUBLISHED: &str = "--glob=refs/aura/published";
    const HUB_SENT: &str = "--glob=refs/aura/target";
    let seed = aura_engine_cloud::workspace::HUB_HEAD_REF;
    let known = git(
        root,
        &["for-each-ref", "--format=%(refname)", "refs/remotes", seed],
    )
    .await?;
    let mut exclude = Vec::new();
    if known.lines().any(|name| name.starts_with("refs/remotes/")) {
        exclude.push("--remotes");
    }
    if known.lines().any(|name| name == seed) {
        exclude.extend([seed, HUB_PUBLISHED, HUB_SENT]);
    }
    if exclude.is_empty() {
        return Err(UNREADABLE);
    }
    Ok(exclude)
}

async fn inspect(root: &Path) -> Result<WorkReply> {
    let lines = |text: String| {
        text.lines()
            .take(checkpoint::MAX_LIST)
            .map(str::to_owned)
            .collect()
    };
    let mut log = vec!["log", "--oneline", "-50", "HEAD", "--branches", "--not"];
    log.extend(saved_elsewhere(root).await?);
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
        unpushed: lines(git(root, &log).await?),
    })
}

/// A checkpoint the broker would not take, with what the workspace holds.
///
/// Nothing left the machine, so this is a failed checkpoint. It still
/// names the branch and lists the work, read here without the broker, so
/// the guards can tell a workspace with nothing to lose from one that
/// could not be read. When that reading fails too, the refusal stands
/// alone and nothing is known.
async fn unsaved(root: &Path) -> Result<WorkReply> {
    let read = async {
        let WorkReply::Inspection {
            uncommitted,
            unpushed,
        } = inspect(root).await?
        else {
            return Err(UNREADABLE);
        };
        let head = git(root, &["rev-parse", "--verify", "HEAD"]).await?;
        // Exits non-zero on a detached HEAD, which has no branch to name.
        let branch = git(root, &["symbolic-ref", "--short", "-q", "HEAD"])
            .await
            .map_or_else(
                |_| checkpoint::DETACHED.to_owned(),
                |name| name.trim().into(),
            );
        Ok((branch, head.trim().to_owned(), unpushed, uncommitted))
    };
    let (branch, head, ahead, dirty) = read.await.map_err(|_: (StatusCode, &str)| NO_ACCESS)?;
    let mut failed = checkpoint::Failed::new(checkpoint::FailKind::Other, NO_ACCESS.1);
    failed.branch = Some(branch);
    failed.head = Some(head);
    failed.ahead = ahead.into();
    failed.dirty = dirty.into();
    Ok(WorkReply::Recovery {
        report: checkpoint::Report::Failed(failed),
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
