//! Following the cloud runner's live feed into the hub's
//! ([`RunnerLink::follow_live`]) while the hub's queue has entries
//! waiting or running: an idle runner may hibernate, so nothing keeps a
//! socket to it open then. The feed followed is always the current
//! link's: a runner linked anew is followed within [`BUSY_POLL`]. A step
//! that begins or a run that ends on the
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

    /// Follow `link`'s feed until `queue` is idle, the runner is linked
    /// anew (a recycle, a replacement, a move) or `quit`, passing on each
    /// wake it asks for to the poll. A link taken out isn't stopped, so
    /// its feed would otherwise be followed, dark, for as long as merges
    /// keep the queue busy.
    async fn follow_while_busy(
        &self,
        link: &Arc<RunnerLink>,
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
                        if !self.links(link).await || !queue_busy(queue).await {
                            break;
                        }
                    }
                }
            }
            session.cancel();
        };
        tokio::join!(link.follow_live(&session), watching);
    }

    /// Whether the hub still follows the runner through `link`.
    async fn links(&self, link: &Arc<RunnerLink>) -> bool {
        (self.link.read().await.as_ref()).is_some_and(|now| Arc::ptr_eq(now, link))
    }
}
