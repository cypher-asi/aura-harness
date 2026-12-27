//! A channel's request to move where its repo's merges land, or to say
//! where they do. A user's move to the cloud while a merge lands here
//! first stills the queue: it stops that merge, or waits for it to end,
//! saying which as it goes ([`Handover`]).

use super::{coordinators, QueueService};
use aura_exec_merge_queue::{MergeQueue, MergeStatus};
use std::time::Duration;

/// How a user's move to the cloud treats a merge landing here: without
/// one, the move is refused while a merge lands.
pub(crate) struct Handover {
    /// The signed-in desktop user's cloud hub, when one is active.
    pub(crate) device: crate::hub_switch::HubSwitch,
    /// Stop that merge now; it waits again, uncharged, for the cloud
    /// runner. Otherwise the move waits for it to end.
    pub(crate) stop_running: bool,
    /// Told what the move waits on as it does
    pub(crate) say: Box<dyn Fn(String) + Send + Sync>,
}

/// Longest a move waits, after stopping the merge landing here, for the
/// queue to be still: the processor's own stop waits up to 45 s.
const STOPPED_WAIT: Duration = Duration::from_secs(60);
/// How often a waiting move looks again whether the queue is still.
const DRAINED_POLL: Duration = Duration::from_secs(2);

/// Run a channel placement request against the same queue its pushes use.
pub(crate) async fn switch_runner(
    channel_id: &str,
    requested: Option<bool>,
    handover: Option<Handover>,
) -> Result<String, String> {
    if requested == Some(false) {
        if let Some(why) = super::refuse_local_landing() {
            return Err(why.to_string());
        }
    }
    let (service, queue) = coordinators::repo_queue_of(channel_id)
        .await
        .ok_or("This channel has no open merge queue")?;
    if service.hub.is_cloud_hub() && requested.is_some() {
        return Err("Placement changes require the controlling desktop.".into());
    }
    let Some(hook) = &queue.runner else {
        return if requested == Some(true) {
            Err("Requested cloud; effective local. A cloud runner requires a GitHub queue".into())
        } else {
            Ok("Requested local; effective local (local-only repository); no handoff".into())
        };
    };
    // Only a desktop user can opt into recovering an unlinked queue.
    // Coordinator requests have no Handover and still require a clean drain.
    let user_requested = handover.is_some();
    let held = match handover.filter(|_| requested == Some(true)) {
        Some(handover) => {
            // Reject unavailable transfers before interrupting a local run.
            if !super::super::runner::cloud().is_some_and(|hub| hub.managed_fleet()) {
                return Err(
                    "Cloud handoff requires a managed connection. Local ownership is unchanged."
                        .into(),
                );
            }
            // An independent runner can still land when the hub is
            // unavailable. Never stop a local merge during a grant check.
            if let Err(why) = handover.device.orchestrate_running().await {
                (handover.say)(format!(
                    "Cloud hub access could not be confirmed. {why}. Continuing the runner switch."
                ));
            }
            service.hand_over(&queue.queue, &handover).await?;
            true
        }
        None => false,
    };
    let result = hook
        .switch(&service.poll_job(&queue), requested, user_requested)
        .await;
    if held && result.is_err() {
        queue.queue.drain_for(Duration::ZERO);
    }
    result
}

impl QueueService {
    /// Still `queue` for a move to the cloud: hold its next steps, and
    /// stop or wait out the one under way as `handover` says. The hold is
    /// let go if the queue never stills.
    async fn hand_over(&self, queue: &MergeQueue, handover: &Handover) -> Result<(), String> {
        let drain = crate::event_loop::factory::runner::DRAIN;
        if queue.drain_for(drain) {
            return Ok(());
        }
        let running = queue
            .entries()
            .await
            .into_iter()
            .find(|entry| entry.status == MergeStatus::Running)
            .map_or_else(
                || "The merge under way".to_string(),
                |entry| format!("{} ({})", entry.id, entry.branch),
            );
        let wait = if handover.stop_running {
            (handover.say)(format!(
                "stopping {running} here; it waits again, uncharged, for the cloud runner"
            ));
            self.processors.restart(queue).await;
            STOPPED_WAIT
        } else {
            (handover.say)(format!(
                "waiting for {running} to finish here; merges move to the cloud after it"
            ));
            drain
        };
        let deadline = tokio::time::Instant::now() + wait;
        while !queue.drained() {
            if tokio::time::Instant::now() >= deadline {
                queue.drain_for(Duration::ZERO);
                return Err(format!(
                    "{running} is still landing here; merges stay on this computer"
                ));
            }
            tokio::time::sleep(DRAINED_POLL).await;
        }
        Ok(())
    }
}
