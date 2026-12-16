//! Where each terminal was, kept across a restart of the app.
//!
//! `<data_dir>/sessions/<agent>/terminal.json` holds the terminal's home
//! and the folder it is in, written whenever that folder changes. Its
//! exported variables are not kept: they may hold secrets, and stay in
//! memory. A file that is missing or doesn't read opens the terminal in
//! its home; a failed write only costs the folder on the next start.
//! A cloud agent's terminal is kept the same way, marked as its machine's.

use aura_core_types::AgentId;
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use tracing::warn;

/// Name of an agent's terminal file in its sessions folder.
const FILE: &str = "terminal.json";

/// What is kept of a terminal.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(super) struct KeptPlace {
    /// The computer its shell was on; files from before cloud terminals
    /// were kept are this one's
    #[serde(default)]
    pub(super) machine: super::Machine,
    /// The chat's folder when it was written
    pub(super) home: PathBuf,
    /// The folder the terminal was in
    pub(super) cwd: PathBuf,
}

fn file(root: &Path, agent: AgentId) -> PathBuf {
    root.join(agent.to_hex()).join(FILE)
}

/// What is kept of `agent`'s terminal under `root`, when its folder is
/// still there. A folder on a cloud machine can't be looked at from
/// here: a line run in one that is gone runs in the machine's project
/// folder.
pub(super) async fn read(root: &Path, agent: AgentId) -> Option<KeptPlace> {
    let text = tokio::fs::read_to_string(file(root, agent)).await.ok()?;
    let kept: KeptPlace = serde_json::from_str(&text).ok()?;
    if kept.machine == super::Machine::Cloud {
        return Some(kept);
    }
    let is_dir = tokio::fs::metadata(&kept.cwd)
        .await
        .is_ok_and(|meta| meta.is_dir());
    is_dir.then_some(kept)
}

/// Keep `place` as where `agent`'s terminal is, under `root`.
pub(super) async fn write(root: &Path, agent: AgentId, place: &KeptPlace) {
    if let Err(e) = try_write(&file(root, agent), place).await {
        warn!(%agent, error = %e, "Failed to keep the terminal's folder");
    }
}

/// Write `place` to `path` whole: to a file beside it, then renamed.
async fn try_write(path: &Path, place: &KeptPlace) -> std::io::Result<()> {
    if let Some(dir) = path.parent() {
        tokio::fs::create_dir_all(dir).await?;
    }
    let text = serde_json::to_string(place)?;
    let tmp = path.with_extension("json.tmp");
    tokio::fs::write(&tmp, text).await?;
    tokio::fs::rename(&tmp, path).await
}
