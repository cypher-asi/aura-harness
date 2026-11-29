//! The disk check a cloud machine makes before each turn
//! ([`aura_engine_cloud::disk::guard`]).

use super::super::WsContext;
use crate::protocol::ErrorMsg;

/// On a cloud machine, keep its disk from filling before the turn
/// ([`aura_engine_cloud::disk::guard`]): prune build caches when it is
/// getting full, refuse the turn when it still is.
pub(super) async fn guard_disk(ctx: &WsContext) -> Result<(), ErrorMsg> {
    let Some(workspace) = ctx
        .cloud
        .as_ref()
        .and_then(|cloud| cloud.workspace())
        .map(std::path::Path::to_path_buf)
    else {
        return Ok(());
    };
    let guarded =
        tokio::task::spawn_blocking(move || aura_engine_cloud::disk::guard(&workspace)).await;
    match guarded {
        Ok(Ok(_)) | Err(_) => Ok(()),
        Ok(Err(full)) => Err(ErrorMsg {
            code: "disk_full".into(),
            message: full.to_string(),
            recoverable: true,
            support_id: None,
        }),
    }
}
