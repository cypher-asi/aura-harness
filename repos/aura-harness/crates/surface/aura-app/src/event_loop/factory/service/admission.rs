//! Admission of a push observed in an agent turn.
//!
//! A push that names no remote, from an agent on a cloud machine, is a
//! branch shipped where there is no `origin` to push to (a managed
//! slot): its commit is only on that machine. Before the queue takes it,
//! the cloud hub brings the branch home and publishes it
//! ([`CloudHub::ship_home`]), and the queue gets the push from `origin`.
//! When that fails nothing is queued, and the agent is told why: an
//! entry whose commit no queue can fetch would only fail later as "gone".

use super::*;
use aura_engine_cloud::hub::CloudHub;
use aura_exec_merge_queue::QueuedPush;

/// `push` as the queue takes it: published by `cloud` first when it
/// names no remote and `agent` runs on one of `cloud`'s machines,
/// unchanged otherwise.
///
/// # Errors
/// Why the hub could not take the branch from the machine or publish it.
pub(crate) async fn brought_home(
    cloud: Option<&CloudHub>,
    agent: AgentId,
    push: QueuedPush,
) -> Result<QueuedPush, String> {
    let Some(cloud) = cloud.filter(|cloud| push.remote.is_none() && cloud.is_placed(agent)) else {
        return Ok(push);
    };
    cloud.ship_home(agent, &push).await.map_err(|why| {
        format!(
            "{} is only on the cloud machine, and the hub could not publish it: {why}",
            push.branch
        )
    })
}

impl QueueService {
    /// Queue `observed` in the queue of the repo its agent works in.
    pub(super) async fn take(self: &Arc<Self>, observed: ObservedPush) {
        let ObservedPush { agent, push } = observed;
        let ui = AgentUi::new(self.commands.clone(), agent);
        let Some(folder) = lock(&self.hub.registry).project_folder(agent) else {
            warn!(%agent, branch = %push.branch, "A push from an agent with no folder; not queued");
            return;
        };
        let admitted = self.admit(agent, push, &folder).await;
        let note = admitted.unwrap_or_else(|why| {
            warn!(%agent, %why, "Could not queue a push");
            journal::not_queued(agent, &why);
            Some(format!("Merge queue: could not queue the push: {why}"))
        });
        if let Some(note) = note {
            info!(%agent, %note, "Push queued");
            ui.send(system_message(note)).await;
        }
    }

    /// Queue `push` of `agent`, which works in `folder`: the note for its
    /// chat, or none when the target holds the push already.
    async fn admit(
        self: &Arc<Self>,
        agent: AgentId,
        push: QueuedPush,
        folder: &std::path::Path,
    ) -> Result<Option<String>, String> {
        let cloud = crate::event_loop::factory::runner::cloud();
        let push = brought_home(cloud.as_deref(), agent, push).await?;
        let repo = queue_repo(&self.hub, folder)
            .await
            .map_err(|e| e.to_string())?;
        let repo_queue = self.queue_for(repo).await?;
        let (top, target) = (&repo_queue.queue.repo().top, repo_queue.target());
        if aura_exec_merge_queue::scan::branches::holds_push(top, &target, &push).await {
            info!(%agent, branch = %push.branch, head = %push.head, "Target already contains push; not queued");
            return Ok(None);
        }
        // Only a branch with work to land belongs on the agent's report.
        crate::event_loop::inbox::note_push(&self.hub, agent, &push.branch).await;
        let request = MergeRequest {
            push,
            origin: origin_of(&self.hub, agent),
        };
        let branch = request.push.branch.clone();
        let enqueued = match &repo_queue.runner {
            Some(runner) => runner.forward(&repo_queue.queue, request).await,
            None => repo_queue.queue.enqueue(request).await,
        }
        .map_err(|e| e.to_string())?;
        journal::enqueued(&repo_queue, agent, &branch, &enqueued);
        if !matches!(enqueued, Enqueued::Duplicate(_)) {
            self.retire(agent, &branch);
            self.scan_overlaps(&repo_queue, enqueued.id());
        }
        Ok(queued_note(&branch, &target, &enqueued))
    }
}
