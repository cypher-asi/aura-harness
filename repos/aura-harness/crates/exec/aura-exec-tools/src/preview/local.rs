//! [`LocalPreviews`]: the keeper of agents running on this computer. Its
//! links are `http://localhost:<port>`: they never leave the computer, so
//! they carry no token.

use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use async_trait::async_trait;
use aura_core_types::preview::{PreviewLabel, PreviewLink};
use aura_core_types::AgentId;

use super::{answering, BoardEntry, BoardLimits, PortProbe, PreviewBoard, PreviewKeeper, TcpProbe};

/// What a local link says about where it opens.
pub const LOCAL_NOTE: &str =
    "this computer only; public links are for agents running on a cloud machine";

/// The links of agents on this computer.
pub struct LocalPreviews {
    board: Mutex<PreviewBoard>,
    probe: Arc<dyn PortProbe>,
}

impl Default for LocalPreviews {
    fn default() -> Self {
        Self::with_probe(Arc::new(TcpProbe))
    }
}

impl LocalPreviews {
    /// A keeper checking ports with `probe`.
    #[must_use]
    pub fn with_probe(probe: Arc<dyn PortProbe>) -> Self {
        Self {
            board: Mutex::new(PreviewBoard::new(BoardLimits::LOCAL)),
            probe,
        }
    }

    fn board(&self) -> MutexGuard<'_, PreviewBoard> {
        // A board is plain data: a panic mid-change leaves it usable.
        self.board.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Every live link, by label.
    #[must_use]
    pub fn links(&self) -> Vec<PreviewLink> {
        self.board().entries().map(link).collect()
    }

    /// Probe every published port once and drop the links whose port
    /// stopped answering ([`super::MISSES_TO_DROP`] sweeps in a row);
    /// returns those dropped.
    pub async fn sweep(&self) -> Vec<BoardEntry> {
        let ports = self.board().ports();
        if ports.is_empty() {
            return Vec::new();
        }
        let open = answering(self.probe.as_ref(), ports).await;
        self.board().sweep(&|port| open.contains(&port))
    }
}

/// The local link of `entry`.
fn link(entry: &BoardEntry) -> PreviewLink {
    PreviewLink {
        label: entry.label.clone(),
        port: entry.port,
        agent_id: entry.agent.to_hex(),
        url: format!("http://localhost:{}", entry.port),
        note: Some(LOCAL_NOTE.to_string()),
    }
}

#[async_trait]
impl PreviewKeeper for LocalPreviews {
    async fn publish(
        &self,
        agent: AgentId,
        label: PreviewLabel,
        port: u16,
    ) -> Result<PreviewLink, String> {
        if !self.probe.answers(port).await {
            return Err(format!(
                "nothing answers on port {port}: start the server first (run_command with \
                 background: true), then publish it"
            ));
        }
        let mut board = self.board();
        board
            .publish(agent, label.clone(), port)
            .map_err(|err| err.to_string())?;
        board.get(&label).map(link).ok_or_else(|| {
            // Just published under this lock.
            format!("`{label}` was lost as it was published")
        })
    }

    async fn unpublish(&self, agent: AgentId, label: &PreviewLabel) -> Result<(), String> {
        self.board()
            .unpublish(agent, label)
            .map(|_| ())
            .map_err(|err| err.to_string())
    }

    fn list(&self, agent: AgentId) -> Vec<PreviewLink> {
        self.board().of(agent).iter().map(link).collect()
    }
}
