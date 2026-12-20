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
use aura_exec_merge_queue::{QueuedPush, ShippedFrom};

/// A branch a cloud machine shipped that the hub could not publish.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct NotPublished {
    /// The branch
    pub branch: String,
    /// Why, as the hub said it
    pub why: String,
}

impl NotPublished {
    /// The line for the agent's chat and the journal.
    fn line(&self) -> String {
        format!(
            "Merge queue: {} was not queued. Its commit is only on the cloud machine, and \
             the hub could not publish it: {}",
            self.branch, self.why
        )
    }

    /// What the agent is told to act on: its ship said the branch was
    /// queued, so nothing else tells it the work never left.
    fn notice(&self, to: AgentId) -> Notice {
        let prompt = format!(
            "Your git_ship of `{}` reported the branch queued, but it was not: its commit \
             never left your machine. The app on the user's computer tried to take the \
             branch from your machine and publish it, and could not: {}\n\nThe commit is \
             still on that branch in your workspace. Fix what this names if it is yours to \
             fix, then call git_ship again. If it says your machine's node is too old, or \
             that only the user can act, say so in your report and stop.",
            self.branch, self.why
        );
        Notice {
            to,
            shown: self.line(),
            prompt,
            inbox: None,
            topic: Some(super::super::conflicts::entry_topic(&self.branch)),
            urgent: true,
        }
    }
}

/// `push` as the queue takes it: published by `cloud` first when it
/// names no remote and `agent` runs on one of `cloud`'s machines,
/// unchanged otherwise.
///
/// # Errors
/// The hub could not take the branch from the machine or publish it.
pub(crate) async fn brought_home(
    cloud: Option<&CloudHub>,
    agent: AgentId,
    push: QueuedPush,
) -> Result<QueuedPush, NotPublished> {
    let Some(cloud) = cloud.filter(|cloud| push.remote.is_none() && cloud.is_placed(agent)) else {
        return Ok(push);
    };
    cloud
        .ship_home(agent, &push)
        .await
        .map_err(|why| NotPublished {
            branch: push.branch.clone(),
            why: why.to_string(),
        })
}

/// Where `agent` runs as it ships: on one of `cloud`'s machines, else
/// on this computer. Read at the ship and kept on its entry, since the
/// agent may move or be archived while the entry stays listed.
fn shipped_from(cloud: Option<&CloudHub>, agent: AgentId) -> ShippedFrom {
    ShippedFrom::of(cloud.is_some_and(|cloud| cloud.is_placed(agent)))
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
        let cloud = crate::event_loop::factory::runner::cloud();
        let from = shipped_from(cloud.as_deref(), agent);
        let push = match brought_home(cloud.as_deref(), agent, push).await {
            Ok(push) => push,
            Err(refused) => return self.tell_not_published(agent, &refused),
        };
        let admitted = self.admit((agent, from), push, &folder).await;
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

    /// Tell `agent` its ship was not queued: urgently, since its tool
    /// result said it was.
    fn tell_not_published(&self, agent: AgentId, refused: &NotPublished) {
        warn!(%agent, branch = %refused.branch, why = %refused.why, "A cloud machine's branch could not be published; not queued");
        journal::not_queued(agent, &refused.line());
        if self.hub.notices.send(refused.notice(agent)).is_err() {
            warn!(%agent, "The loop is gone; an unpublished ship was not reported");
        }
    }

    /// Queue `push` of `agent`, which works in `folder` and ran `from`
    /// there when it shipped: the note for its chat, or none when the
    /// target holds the push already.
    async fn admit(
        self: &Arc<Self>,
        (agent, from): (AgentId, ShippedFrom),
        push: QueuedPush,
        folder: &std::path::Path,
    ) -> Result<Option<String>, String> {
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
            origin: Origin {
                shipped_from: Some(from),
                ..origin_of(&self.hub, agent)
            },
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_ship_with_no_cloud_hub_is_from_this_computer() {
        let agent = AgentId::new([3; 32]);
        assert_eq!(shipped_from(None, agent), ShippedFrom::Local);
    }

    #[test]
    fn an_unpublished_ship_reaches_its_agent_as_an_urgent_notice_on_the_branch() {
        let refused = NotPublished {
            branch: "aura/fix-rus1".to_string(),
            why: "the machine's node is older than this app".to_string(),
        };
        let agent = AgentId::new([3; 32]);
        let notice = refused.notice(agent);
        assert_eq!(notice.to, agent);
        assert!(notice.urgent, "its tool result said queued; it must hear");
        assert_eq!(
            notice.topic,
            Some(crate::event_loop::factory::conflicts::entry_topic(
                "aura/fix-rus1"
            ))
        );
        for text in [&notice.shown, &notice.prompt] {
            assert!(text.contains("aura/fix-rus1"), "{text}");
            assert!(text.contains("older than this app"), "{text}");
        }
        assert!(notice.shown.contains("was not queued"), "{}", notice.shown);
        assert!(
            notice.prompt.contains("git_ship again"),
            "{}",
            notice.prompt
        );
    }
}
