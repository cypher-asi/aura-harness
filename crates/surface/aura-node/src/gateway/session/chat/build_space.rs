//! Making room on a cloud machine's disk before a turn: agents' builds
//! fill `target/`, and once the disk is full this node can't record the
//! turn's prompt. Only build files under the workspace's `target/` go
//! ([`aura_engine_cloud::build_space`]).

use std::path::Path;

use crate::gateway::session::WsContext;
use crate::protocol::{ErrorMsg, OutboundMessage};
use aura_engine_cloud::build_space::{clean_if_low, DiskSpace};
use tokio::sync::mpsc;

/// The code of the note saying what was freed: a recoverable error, which
/// the hub shows in the agent's chat as a warning.
pub(super) const FREED_CODE: &str = "build_files_freed";

/// On a cloud node whose disk is low, delete the workspace's stale build
/// files and say what that freed on `outbound_tx`.
pub(super) async fn free_build_space_if_low(
    ctx: &WsContext,
    outbound_tx: &mpsc::Sender<OutboundMessage>,
) {
    let Some(workspace) = ctx
        .cloud
        .as_ref()
        .and_then(|cloud| cloud.workspace())
        .map(Path::to_path_buf)
    else {
        return;
    };
    let cleaned = tokio::task::spawn_blocking(move || clean_if_low(&workspace, DiskSpace::of_path));
    let Ok(Some(freed)) = cleaned.await else {
        return;
    };
    let _ = outbound_tx.try_send(OutboundMessage::Error(ErrorMsg {
        code: FREED_CODE.into(),
        message: format!("Its machine was low on disk. {}", freed.note()),
        recoverable: true,
        support_id: None,
    }));
}
