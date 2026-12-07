//! Admission of a push observed in an agent turn.

use super::*;

impl QueueService {
    /// Queue `observed` in the queue of the repo its agent works in.
    pub(super) async fn take(self: &Arc<Self>, observed: ObservedPush) {
        let ObservedPush { agent, push } = observed;
        let ui = AgentUi::new(self.commands.clone(), agent);
        let Some(folder) = lock(&self.hub.registry).project_folder(agent) else {
            warn!(%agent, branch = %push.branch, "A push from an agent with no folder; not queued");
            return;
        };
        let queued = async {
            let repo = queue_repo(&self.hub, &folder)
                .await
                .map_err(|e| e.to_string())?;
            let repo_queue = self.queue_for(repo).await?;
            if aura_exec_merge_queue::scan::branches::holds_push(
                &repo_queue.queue.repo().top,
                &repo_queue.target(),
                &push,
            )
            .await
            {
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
            Ok::<_, String>(queued_note(&branch, &repo_queue.target(), &enqueued))
        };
        let note = queued.await.unwrap_or_else(|why| {
            warn!(%agent, %why, "Could not queue a push");
            journal::not_queued(agent, &why);
            Some(format!("Merge queue: could not queue the push: {why}"))
        });
        if let Some(note) = note {
            info!(%agent, %note, "Push queued");
            ui.send(system_message(note)).await;
        }
    }
}
