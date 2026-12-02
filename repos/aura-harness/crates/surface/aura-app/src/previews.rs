//! The preview links of agents running on this computer: the keeper the
//! preview tools publish to, and the sweep that drops a link once its
//! port stops answering.
//!
//! The sweep runs only while there are links: the first publish starts
//! it, and it ends once the board is empty.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Weak};

use async_trait::async_trait;
use aura_core_types::preview::{PreviewLabel, PreviewLink};
use aura_core_types::AgentId;
use aura_exec_tools::preview::{LocalPreviews, PortProbe, PreviewKeeper, SWEEP_EVERY};

/// This computer's links, swept while there are any.
pub(crate) struct AppPreviews {
    keeper: LocalPreviews,
    sweeping: AtomicBool,
    me: Weak<AppPreviews>,
}

impl AppPreviews {
    /// A keeper probing loopback TCP.
    pub(crate) fn new() -> Arc<Self> {
        Self::with_probe(Arc::new(aura_exec_tools::preview::TcpProbe))
    }

    /// A keeper probing with `probe`.
    pub(crate) fn with_probe(probe: Arc<dyn PortProbe>) -> Arc<Self> {
        Arc::new_cyclic(|me| Self {
            keeper: LocalPreviews::with_probe(probe),
            sweeping: AtomicBool::new(false),
            me: me.clone(),
        })
    }

    /// Every live link on this computer.
    pub(crate) fn links(&self) -> Vec<PreviewLink> {
        self.keeper.links()
    }

    /// The live links `agent` published.
    pub(crate) fn links_of(&self, agent: AgentId) -> Vec<PreviewLink> {
        self.keeper.list(agent)
    }

    /// Start the sweep unless it runs.
    fn ensure_sweep(&self) {
        if self.sweeping.swap(true, Ordering::AcqRel) {
            return;
        }
        let me = self.me.clone();
        tokio::spawn(async move { sweep_while_linked(me).await });
    }
}

/// Sweep every [`SWEEP_EVERY`] until the board is empty or the keeper
/// is gone.
async fn sweep_while_linked(me: Weak<AppPreviews>) {
    loop {
        tokio::time::sleep(SWEEP_EVERY).await;
        let Some(previews) = me.upgrade() else {
            return;
        };
        for gone in previews.keeper.sweep().await {
            tracing::info!(label = %gone.label, port = gone.port, agent = %gone.agent, "dropped a preview link whose port stopped answering");
        }
        if previews.keeper.links().is_empty() {
            previews.sweeping.store(false, Ordering::Release);
            // A publish between the look and the store found the sweep
            // still running: take it on.
            if previews.keeper.links().is_empty() || previews.sweeping.swap(true, Ordering::AcqRel)
            {
                return;
            }
        }
    }
}

#[async_trait]
impl PreviewKeeper for AppPreviews {
    async fn publish(
        &self,
        agent: AgentId,
        label: PreviewLabel,
        port: u16,
    ) -> Result<PreviewLink, String> {
        let link = self.keeper.publish(agent, label, port).await?;
        self.ensure_sweep();
        Ok(link)
    }

    async fn unpublish(&self, agent: AgentId, label: &PreviewLabel) -> Result<(), String> {
        self.keeper.unpublish(agent, label).await
    }

    fn list(&self, agent: AgentId) -> Vec<PreviewLink> {
        self.keeper.list(agent)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct AlwaysOpen;

    #[async_trait]
    impl PortProbe for AlwaysOpen {
        async fn answers(&self, _port: u16) -> bool {
            true
        }
    }

    #[tokio::test]
    async fn a_publish_starts_the_sweep_and_lists_the_link() {
        let previews = AppPreviews::with_probe(Arc::new(AlwaysOpen));
        let agent = AgentId::new([3; 32]);
        let link = previews
            .publish(agent, PreviewLabel::parse("web").unwrap(), 5173)
            .await
            .unwrap();
        assert_eq!(link.url, "http://localhost:5173");
        assert!(previews.sweeping.load(Ordering::Acquire));
        assert_eq!(previews.links_of(agent), vec![link.clone()]);
        assert_eq!(previews.links(), vec![link]);
        assert!(previews.links_of(AgentId::new([4; 32])).is_empty());
    }
}
