//! Following the cloud runner's live feed into the hub's
//! ([`RunnerLink::follow_live`]) while the hub's queue has entries
//! waiting or running: an idle runner may hibernate, so nothing keeps a
//! socket to it open then. A step that begins or a run that ends on the
//! runner wakes the poll at once ([`RunnerLink::poll_now`]). And the
//! runs' whole logs, which stay on the runner, read on demand.

use super::{queue_busy, RunnerHook, BUSY_POLL};
use aura_exec_merge_queue::runner::RunnerLink;
use aura_exec_merge_queue::{LogChunk, LogQuery, MergeQueue};
use std::sync::Arc;
use tokio_util::sync::CancellationToken;

impl RunnerHook {
    /// Part of a run's whole log, as the linked runner kept it; `None`
    /// when no runner is linked or it has no such log.
    pub(in crate::event_loop::factory) async fn log(&self, query: &LogQuery) -> Option<LogChunk> {
        let link = self.link.read().await.clone()?;
        match link.log(query).await {
            Ok(chunk) => chunk,
            Err(error) => {
                tracing::debug!(%error, entry = %query.id, "The runner sent no run log");
                None
            }
        }
    }

    /// Follow the runner's live feed into `queue`'s whenever it is busy,
    /// until `quit`.
    pub(in crate::event_loop::factory) async fn follow_live(
        self: Arc<Self>,
        queue: MergeQueue,
        quit: CancellationToken,
    ) {
        while !quit.is_cancelled() {
            let link = self.link.read().await.clone();
            match link {
                Some(link) if queue_busy(&queue).await => {
                    self.follow_while_busy(&link, &queue, &quit).await;
                }
                _ => {
                    tokio::select! {
                        () = quit.cancelled() => return,
                        () = tokio::time::sleep(BUSY_POLL) => {}
                    }
                }
            }
        }
    }

    /// Follow `link`'s feed until `queue` is idle or `quit`, passing on
    /// each wake it asks for to the poll.
    async fn follow_while_busy(
        &self,
        link: &RunnerLink,
        queue: &MergeQueue,
        quit: &CancellationToken,
    ) {
        let session = quit.child_token();
        let watching = async {
            loop {
                tokio::select! {
                    () = quit.cancelled() => break,
                    () = link.poll_now().notified() => self.wake.notify_one(),
                    () = tokio::time::sleep(BUSY_POLL) => {
                        if !queue_busy(queue).await {
                            break;
                        }
                    }
                }
            }
            session.cancel();
        };
        tokio::join!(link.follow_live(&session), watching);
    }
}
