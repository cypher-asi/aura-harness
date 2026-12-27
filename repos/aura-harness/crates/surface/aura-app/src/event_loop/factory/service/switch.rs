//! A channel's request to move where its repo's merges land, or to say
//! where they do. A user's move to the cloud while a merge lands here
//! first stills the queue: it stops that merge, or waits for it to end,
//! saying which as it goes ([`Handover`]).

use super::super::runner::Progress;
use super::{coordinators, QueueService};
use aura_engine_cloud::{BootReporter, BootStage};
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
    /// The console for this request only. An unattended retry never owns it.
    pub(crate) boot: BootReporter,
    /// Separate notices and fallback progress when there is no console.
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
    mut handover: Option<Handover>,
) -> Result<String, String> {
    let boot = handover
        .as_mut()
        .map(|h| std::mem::take(&mut h.boot))
        .unwrap_or_default();
    let mut progress = Progress::new(&boot);
    let result = switch(channel_id, requested, handover, &mut progress).await;
    progress.finish(result)
}

async fn switch(
    channel_id: &str,
    requested: Option<bool>,
    handover: Option<Handover>,
    progress: &mut Progress,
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
    let handover = handover.filter(|_| requested == Some(true));
    let mut held = false;
    if let Some(request) = &handover {
        if !super::super::runner::cloud().is_some_and(|hub| hub.managed_fleet()) {
            return Err("Cloud handoff requires a managed connection.".into());
        }
        // Reconnecting to an existing owner has no local work to drain.
        // A real transfer still requires an idle reservation and Git CAS.
        if hook.lease().holds().await {
            progress.step(BootStage::QueueDrain, "Checking for a merge in progress");
            service.hand_over(&queue.queue, request, progress).await?;
            held = true;
        }
    }
    let result = hook
        .switch(
            &service.poll_job(&queue),
            requested,
            user_requested,
            progress,
        )
        .await;
    if held {
        queue.queue.drain_for(Duration::ZERO);
    }
    // A standalone runner needs no hub. Enable a running follower after
    // connection, without delaying the desktop or holding a local drain.
    if let Some(request) = handover.filter(|_| result.is_ok()) {
        request.follow();
    }
    hook.wait_for_attachment(progress, result).await
}

impl Handover {
    fn follow(self) {
        tokio::spawn(async move {
            if let Err(why) = self.device.orchestrate_running().await {
                (self.say)(crate::app_log::mask_message(&format!(
                    "Could not connect the cloud hub to the queue. {why}"
                )));
            }
        });
    }
}

impl QueueService {
    /// Still `queue` for a move to the cloud: hold its next steps, and
    /// stop or wait out the one under way as `handover` says. The hold is
    /// let go if the queue never stills.
    async fn hand_over(
        &self,
        queue: &MergeQueue,
        handover: &Handover,
        progress: &Progress,
    ) -> Result<(), String> {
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
        let (text, wait) = if handover.stop_running {
            (
                "Stopping the local merge so it can run in the cloud",
                STOPPED_WAIT,
            )
        } else {
            ("Waiting for the current local merge to finish", drain)
        };
        if progress.active() {
            progress.waiting(text, Some(wait));
        } else {
            (handover.say)(format!("{text} ({running})"));
        }
        if handover.stop_running {
            self.processors.restart(queue).await;
        }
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
