//! A restart's recovery prompt is redundant if the node still runs the
//! original turn. Adopt its run and stream it, without sending the
//! prompt again or waiting for a second run to become possible.

use super::*;

impl CloudHub {
    pub(super) async fn recover_turn(
        &self,
        run_id: &str,
        turn: &TurnPrompt,
        tx: &mpsc::Sender<RemoteEvent>,
    ) -> u64 {
        let head = self.store.get_head_seq(turn.agent).unwrap_or(0);
        self.mark_turn(
            turn.agent,
            TurnMark::new(run_id, head, &turn.prompt, &turn.request),
        );
        tracing::info!(agent = %turn.agent, run = run_id, "recovering a surviving cloud turn instead of starting another");
        let _ = tx
            .send(RemoteEvent::Status(super::super::RECONNECTED.into()))
            .await;
        head
    }
}
