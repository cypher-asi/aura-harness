//! Render Network transfers as the app sees them (phase R2 of
//! `docs/render-network-and-vault.md`): the hub's one [`Transfers`]
//! table, and a line in an agent's chat with a prompt when one of its
//! transfers ends.

use crate::event_loop::notices::{Notice, NoticeSender};
use aura_core_types::AgentId;
use aura_exec_tools::render_network::transfer::{TransferEnd, TransferKind, TransferNotifier};
use tracing::warn;

/// Tells an agent, through the event loop's notices, that its transfer
/// ended.
pub(super) struct TransferNotices(pub(super) NoticeSender);

impl TransferNotifier for TransferNotices {
    fn ended(&self, end: &TransferEnd) {
        let Some(notice) = notice_for(end) else {
            warn!(agent = %end.agent, transfer = %end.id, "A Render transfer ended for no known agent");
            return;
        };
        if self.0.send(notice).is_err() {
            warn!(transfer = %end.id, "The event loop is gone; a Render transfer's end isn't told");
        }
    }
}

/// The notice for `end`: one chat line, and a prompt so the agent can
/// carry on. `None` when its agent isn't a hex id.
pub(super) fn notice_for(end: &TransferEnd) -> Option<Notice> {
    let to = AgentId::from_hex(&end.agent).ok()?;
    let what = match end.kind {
        TransferKind::Upload => "upload",
        TransferKind::Download => "download",
    };
    let outcome = if end.ok { "finished" } else { "failed" };
    let shown = format!(
        "Render Network {what} {} {outcome}: {}",
        end.id, end.summary
    );
    let next = match (end.kind, end.ok) {
        (TransferKind::Upload, true) => {
            "The scene is on Render Network; estimate and submit the job when ready."
        }
        (TransferKind::Download, true) => "The frames are in your workspace.",
        (_, false) => "Check render_network_transfer_status and start it again if it should.",
    };
    Some(Notice {
        to,
        shown: shown.clone(),
        prompt: format!("{shown}\n\n{next}"),
        inbox: None,
        topic: Some(format!("render-transfer:{}", end.id)),
        urgent: false,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn end(agent: &str, ok: bool) -> TransferEnd {
        TransferEnd {
            id: "tr-1".to_string(),
            agent: agent.to_string(),
            kind: TransferKind::Download,
            ok,
            summary: "downloaded 3 frames".to_string(),
        }
    }

    #[test]
    fn a_finished_transfer_is_a_notice_for_its_agent() {
        let agent = AgentId::generate();
        let notice = notice_for(&end(&agent.to_hex(), true)).unwrap();
        assert_eq!(notice.to, agent);
        assert_eq!(notice.topic.as_deref(), Some("render-transfer:tr-1"));
        assert!(
            notice.shown.contains("download tr-1 finished"),
            "{}",
            notice.shown
        );
        assert!(
            notice.prompt.contains("in your workspace"),
            "{}",
            notice.prompt
        );
        assert!(notice_for(&end("unknown", true)).is_none());
    }

    #[test]
    fn the_notifier_sends_the_notice() {
        let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
        let agent = AgentId::generate();
        TransferNotices(tx).ended(&end(&agent.to_hex(), false));
        let notice = rx.try_recv().unwrap();
        assert!(notice.shown.contains("failed"), "{}", notice.shown);
    }
}
