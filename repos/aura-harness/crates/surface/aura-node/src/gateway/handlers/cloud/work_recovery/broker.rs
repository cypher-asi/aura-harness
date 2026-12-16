//! One authenticated host connection is one lease. Only control frames and
//! Git objects cross it. Never give a child the socket or a remote URL.
use super::{checkpoint, git, Path, Result, WorkReply, WorkRequest, NO_ACCESS, UNREADABLE};
use checkpoint::{CheckpointRequest, Report, Restore, RestoreState};
use serde::{Deserialize, Serialize};
use std::time::{Duration, SystemTime, UNIX_EPOCH};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::UnixStream,
    time::timeout,
};

mod pack;

#[derive(Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
struct Target {
    reference: String,
    sha: String,
}

#[derive(Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
struct Scope {
    node: String,
    member: String,
    operation: String,
    target: Option<Target>,
}

#[derive(Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
struct Lease {
    scope: Scope,
    repository_id: u64,
    expires_at: u64,
    previous: Option<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Receipt {
    verified: Lease,
    published: Option<String>,
}

impl Lease {
    fn remaining(&self) -> Result<Duration> {
        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_err(|_| NO_ACCESS)?;
        Duration::from_secs(self.expires_at)
            .checked_sub(now)
            .filter(|ttl| !ttl.is_zero() && *ttl <= Duration::from_secs(120))
            .ok_or(NO_ACCESS)
    }

    fn validate(&self, request: &Scope) -> Result<()> {
        if self.repository_id == 0
            || self.scope.node != request.node
            || self.scope.operation != request.operation
            || self.scope.member != request.member
            || (request.target.is_some() && self.scope.target != request.target)
        {
            return Err(NO_ACCESS);
        }
        if let Some(previous) = &self.previous {
            if request.target.is_none()
                || previous.len() != 40
                || !previous.bytes().all(|c| c.is_ascii_hexdigit())
            {
                return Err(NO_ACCESS);
            }
        }
        if let Some(target) = &self.scope.target {
            let prefix = format!("refs/aura/wip/{}/", request.member);
            if target
                .reference
                .strip_prefix(&prefix)
                .is_none_or(str::is_empty)
                || target.sha.len() != 40
                || !target.sha.bytes().all(|c| c.is_ascii_hexdigit())
                || target.sha.bytes().all(|c| c == b'0')
            {
                return Err(NO_ACCESS);
            }
        }
        Ok(())
    }
}

async fn read<T: serde::de::DeserializeOwned>(socket: &mut UnixStream) -> Result<T> {
    let len = socket.read_u16().await.map_err(|_| NO_ACCESS)?;
    let mut bytes = vec![0; usize::from(len)];
    socket.read_exact(&mut bytes).await.map_err(|_| NO_ACCESS)?;
    serde_json::from_slice(&bytes).map_err(|_| NO_ACCESS)
}

async fn open(path: &Path, scope: &Scope) -> Result<(UnixStream, Lease)> {
    let mut socket = UnixStream::connect(path).await.map_err(|_| NO_ACCESS)?;
    // The production endpoint is in a root-owned directory. Test brokers run
    // under the test user on a private temporary socket.
    if !cfg!(test) && socket.peer_cred().map_err(|_| NO_ACCESS)?.uid() != 0 {
        return Err(NO_ACCESS);
    }
    let bytes = serde_json::to_vec(scope).map_err(|_| NO_ACCESS)?;
    let len = u16::try_from(bytes.len()).map_err(|_| NO_ACCESS)?;
    socket.write_u16(len).await.map_err(|_| NO_ACCESS)?;
    socket.write_all(&bytes).await.map_err(|_| NO_ACCESS)?;
    let lease: Lease = read(&mut socket).await?;
    lease.validate(scope)?;
    Ok((socket, lease))
}

pub(super) async fn recover(
    root: &Path,
    request: WorkRequest,
    node: &str,
    path: &Path,
) -> Result<WorkReply> {
    let (member, mut candidate) = match request {
        WorkRequest::Checkpoint { member, max_mb } => {
            let mut save = CheckpointRequest::new(&member);
            save.max_bytes = max_mb * 1024 * 1024;
            let local = checkpoint::prepare_local(root, &save)
                .await
                .map_err(|_| UNREADABLE)?;
            if !local.skipped.is_empty() {
                return Err((
                    axum::http::StatusCode::PAYLOAD_TOO_LARGE,
                    "incomplete checkpoint",
                ));
            }
            (member, Some(local))
        }
        WorkRequest::Restore { member } => (member, None),
        WorkRequest::Inspect { .. } => return Err(NO_ACCESS),
    };
    let scope = Scope {
        node: node.into(),
        member,
        operation: if candidate.is_some() {
            "checkpoint"
        } else {
            "restore"
        }
        .into(),
        target: candidate.as_ref().map(|saved| Target {
            reference: saved.refname.clone(),
            sha: saved.sha.clone(),
        }),
    };
    let (mut socket, lease) = timeout(Duration::from_secs(10), open(path, &scope))
        .await
        .map_err(|_| NO_ACCESS)??;
    timeout(
        lease.remaining()?,
        transfer(root, &mut socket, &lease, candidate.as_mut()),
    )
    .await
    .map_err(|_| NO_ACCESS)??;
    lease.remaining()?;
    let report = match candidate {
        Some(saved) => Report::Saved(saved),
        None => Report::Restore(restore(root, &lease.scope).await?),
    };
    Ok(WorkReply::Recovery { report })
}

async fn transfer(
    root: &Path,
    socket: &mut UnixStream,
    lease: &Lease,
    candidate: Option<&mut checkpoint::Saved>,
) -> Result<()> {
    let mut staged = None;
    let mut published = None;
    if let Some(saved) = candidate {
        if let Some(previous) = &lease.previous {
            let file = pack::receive(socket, previous)
                .await
                .map_err(|_| NO_ACCESS)?;
            pack::import(root, file).await.map_err(|_| NO_ACCESS)?;
            checkpoint::link_previous(root, saved, previous)
                .await
                .map_err(|_| NO_ACCESS)?;
        }
        socket
            .write_all(saved.sha.as_bytes())
            .await
            .map_err(|_| NO_ACCESS)?;
        pack::send(root, socket, &saved.sha)
            .await
            .map_err(|_| NO_ACCESS)?;
        published = Some(saved.sha.as_str());
    } else if let Some(target) = &lease.scope.target {
        staged = Some(
            pack::receive(socket, &target.sha)
                .await
                .map_err(|_| NO_ACCESS)?,
        );
    }
    let receipt: Receipt = read(socket).await?;
    if receipt.verified != *lease || receipt.published.as_deref() != published {
        return Err(NO_ACCESS);
    }
    lease.remaining()?;
    if let Some(file) = staged {
        pack::import(root, file).await.map_err(|_| NO_ACCESS)?;
    }
    Ok(())
}

async fn restore(root: &Path, scope: &Scope) -> Result<Restore> {
    let Some(target) = &scope.target else {
        return Ok(Restore::only(
            RestoreState::NoCheckpoint,
            "no checkpoint on the remote",
        ));
    };
    if !git(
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
        return Ok(Restore::only(
            RestoreState::RefusedDirty,
            "workspace has uncommitted changes",
        ));
    }
    Ok(checkpoint::restore_exact(root, &scope.member, &target.reference, &target.sha).await)
}
