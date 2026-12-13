//! Owner-local private bundles. Only the authenticated calling node is ever
//! read or written. An offer addresses exactly one recipient, not a path on
//! another member's machine; only that recipient can pull it. A move requires
//! a new pull and fresh verification, not replaying an old receipt.

use super::node_client::NodeClient;
use super::CloudHub;
use async_trait::async_trait;
use aura_core_types::AgentId;
use aura_exec_tools::assets::{Asset, Reply, Request, MAX_BYTES};
use serde::{Deserialize, Serialize};
use std::path::Path;
use store::Bundle;

mod store;
#[cfg(all(test, target_os = "linux"))]
mod tests;
mod transfer;

/// The stored offer, not proof of delivery. Both IDs are full member IDs.
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Manifest {
    pub sender: String,
    pub recipient: String,
    pub files: Vec<Asset>,
}

#[derive(Debug, thiserror::Error)]
enum Error {
    #[error("private asset storage: {0}")]
    Storage(#[from] std::io::Error),
    #[error("asset workspace: {0}")]
    Workspace(String),
    #[error("invalid or inconsistent asset response for {0}")]
    Mismatch(String),
    #[error("{0}")]
    Rejected(&'static str),
}

type Transfer<T> = Result<T, Error>;

#[async_trait]
trait Workspace: Sync {
    async fn call(&self, request: Request) -> Transfer<Reply>;
}

#[async_trait]
impl Workspace for NodeClient {
    async fn call(&self, request: Request) -> Transfer<Reply> {
        self.asset(request)
            .await
            .map_err(|err| Error::Workspace(err.to_string()))
    }
}

/// Stage ignored files from `caller` for one authorized recipient. The
/// caller and target must come from the hub's authenticated roster.
///
/// # Errors
/// Invalid selection, unavailable node, interrupted or inconsistent source.
/// Retry the same selection to reuse bytes on disk.
pub async fn stage(
    hub: &CloudHub,
    data_dir: &Path,
    caller: AgentId,
    recipient: AgentId,
    paths: Vec<String>,
) -> Result<String, String> {
    let source = hub.reading_node(caller).map_err(|err| err.to_string())?;
    stage_from(&source, data_dir, caller, recipient, paths)
        .await
        .map_err(|err| err.to_string())
}

/// Inspect expected identities without writing any files on a member.
///
/// # Errors
/// No complete, intact manifest for this recipient and ID.
pub async fn inspect(data_dir: &Path, caller: AgentId, id: &str) -> Result<Manifest, String> {
    Bundle::load(data_dir, caller, id)
        .await
        .map(|bundle| bundle.manifest)
        .map_err(|err| err.to_string())
}

/// Restore on the authenticated caller's current node. Returns identities
/// read back at their final paths, never the offered identities alone.
///
/// # Errors
/// Missing authorization, interrupted transfer, conflict or failed verification.
pub async fn restore(
    hub: &CloudHub,
    data_dir: &Path,
    caller: AgentId,
    id: &str,
) -> Result<Vec<Asset>, String> {
    let target = hub.reading_node(caller).map_err(|err| err.to_string())?;
    let measured = restore_to(&target, data_dir, caller, id)
        .await
        .map_err(|err| err.to_string())?;
    let current = hub.reading_node(caller).map_err(|err| err.to_string())?;
    if current.node() != target.node() || current.base() != target.base() {
        return Err("workspace moved during transfer; restore again".into());
    }
    Ok(measured)
}

async fn stage_from(
    source: &impl Workspace,
    root: &Path,
    sender: AgentId,
    recipient: AgentId,
    mut paths: Vec<String>,
) -> Transfer<String> {
    paths.sort_unstable();
    if !(1..=128).contains(&paths.len())
        || paths.windows(2).any(|p| p[0] == p[1])
        || paths.iter().map(String::len).sum::<usize>() > 12 * 1024
    {
        return Err(Error::Rejected(
            "select 1-128 distinct paths, 12 KiB total at most",
        ));
    }
    let mut files = Vec::with_capacity(paths.len());
    let mut remaining = MAX_BYTES;
    for path in paths {
        let Reply::Identity { file } = source.call(Request::Inspect { path: path.clone() }).await?
        else {
            return Err(Error::Mismatch(path));
        };
        if file.path != path || !store::is_digest(&file.sha256) {
            return Err(Error::Mismatch(path));
        }
        remaining = remaining
            .checked_sub(file.size)
            .ok_or(Error::Rejected("asset bundle exceeds 32 GiB"))?;
        files.push(file);
    }
    let manifest = Manifest {
        sender: sender.to_hex(),
        recipient: recipient.to_hex(),
        files,
    };
    let bundle = Bundle::prepare(root, manifest).await?;
    let _guard = bundle.lock().await?;
    for (index, file) in bundle.manifest.files.iter().enumerate() {
        transfer::upload(source, bundle.object(index), file).await?;
    }
    bundle.publish().await
}

async fn restore_to(
    target: &impl Workspace,
    root: &Path,
    recipient: AgentId,
    id: &str,
) -> Transfer<Vec<Asset>> {
    let bundle = Bundle::load(root, recipient, id).await?;
    let _guard = bundle.lock().await?;
    let mut measured = Vec::with_capacity(bundle.manifest.files.len());
    for (index, file) in bundle.manifest.files.iter().enumerate() {
        measured.push(transfer::download(target, bundle.object(index), file).await?);
    }
    Ok(measured)
}
