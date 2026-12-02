//! What the merge queue service gives channel coordinators: the queue of
//! their channel's repo, read-only ([`channel_queue`]), and a notice as
//! entries land, fail or park ([`QueueService::tell_coordinators`]).

use super::{channel_folders, coordinators_on, has_queue_file, QueueService, RepoQueue, SERVICE};
use crate::event_loop::coordinator_view::notify::{notice_text, GATHER};
use crate::event_loop::notices::Notice;
use aura_core_types::AgentId;
use aura_exec_merge_queue::runner::ActAnswer;
use aura_exec_merge_queue::{Acted, QueueAction, QueueError, QueuePage, RepoPaths};
use std::sync::Arc;
use tracing::warn;

/// The queue channel `channel_id`'s repo has: what it merges into, the
/// repo folder's name, and its live entries with the newest `finished`
/// finished ones. `None` when the service isn't running or the repo has
/// no queue.
pub(crate) async fn channel_queue(
    channel_id: &str,
    finished: usize,
) -> Option<(String, String, QueuePage)> {
    let (_, repo_queue) = repo_queue_of(channel_id).await?;
    let name = repo_queue
        .queue
        .repo()
        .top
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_default();
    let page = repo_queue.queue.page(finished).await;
    Some((repo_queue.target.clone(), name, page))
}

/// Make `action`, asked by `by`, on the queue of channel `channel_id`'s
/// repo: through its cloud runner when one lands it. Tells the owner of
/// the entry it changed, when that isn't `by_agent`. `None` when the
/// repo has no queue.
pub(crate) async fn channel_act(
    channel_id: &str,
    action: QueueAction,
    by: &str,
    by_agent: Option<AgentId>,
) -> Option<Result<ActAnswer, QueueError>> {
    let (service, repo_queue) = repo_queue_of(channel_id).await?;
    let done = match &repo_queue.runner {
        Some(runner) => runner.act(&repo_queue.queue, action, by).await,
        None => repo_queue.queue.act(action, by).await,
    };
    if let Ok(Ok(acted)) = &done {
        service.publish(&repo_queue).await;
        service.tell_owner(acted, by, by_agent);
    }
    Some(done)
}

/// The service and the queue of channel `channel_id`'s repo.
async fn repo_queue_of(channel_id: &str) -> Option<(Arc<QueueService>, Arc<RepoQueue>)> {
    let service = Arc::clone(SERVICE.get()?);
    let folders = channel_folders(&service.hub).await;
    let (_, folder) = folders.into_iter().find(|(id, _)| id == channel_id)?;
    let repo = RepoPaths::of(&folder).await.ok()?;
    let known = service.queues.lock().await.get(&repo.common).cloned();
    let repo_queue = match known {
        Some(found) => found,
        None if has_queue_file(&repo).await => service.queue_for(repo).await.ok()?,
        None => return None,
    };
    Some((service, repo_queue))
}

impl QueueService {
    /// `repo_queue` moved: line up what landed, failed or parked for the
    /// coordinators of the channels on its repo, and send it to them
    /// once [`GATHER`] has passed.
    pub(super) async fn tell_coordinators(self: &Arc<Self>, repo_queue: &RepoQueue) {
        let common = repo_queue.queue.repo().common.clone();
        let entries = repo_queue.queue.entries().await;
        let newest_landing = entries
            .iter()
            .filter(|entry| entry.status == aura_exec_merge_queue::MergeStatus::Merged)
            .max_by_key(|entry| entry.finished_at)
            .map(|entry| entry.id.to_string());
        self.hub
            .coordinated
            .local_git
            .landed(&common, newest_landing);
        let coordinators = coordinators_on(&self.hub, &common).await;
        if !self.notes.look(&common, &entries, &coordinators) {
            return;
        }
        let service = Arc::clone(self);
        tokio::spawn(async move {
            tokio::select! {
                () = service.quit.cancelled() => return,
                () = tokio::time::sleep(GATHER) => {}
            }
            service.send_notes();
        });
    }

    /// Tell the owner of the entry `acted` changed what `by` did, unless
    /// the owner did it.
    fn tell_owner(&self, acted: &Acted, by: &str, by_agent: Option<AgentId>) {
        let Some(entry) = &acted.entry else {
            return;
        };
        let owner = entry.origin.agent.as_deref();
        let Some(to) = owner.and_then(|hex| AgentId::from_hex(hex).ok()) else {
            return;
        };
        if Some(to) == by_agent {
            return;
        }
        let shown = format!("Merge queue: {} (by {by})", acted.said);
        let prompt = format!(
            "{by} changed your merge queue entry for `{}` by hand: {}. Nothing to do unless \
             you were told more.",
            entry.branch, acted.said
        );
        let notice = Notice {
            to,
            shown,
            prompt,
            inbox: None,
        };
        if self.hub.notices.send(notice).is_err() {
            warn!(%to, "The loop is gone; an owner was not told of a change to its entry");
        }
    }

    /// Send each coordinator its waiting lines as one notice.
    fn send_notes(&self) {
        for (to, lines) in self.notes.take() {
            let (shown, prompt) = notice_text(&lines);
            let notice = Notice {
                to,
                shown,
                prompt,
                inbox: None,
            };
            if self.hub.notices.send(notice).is_err() {
                warn!(%to, "The loop is gone; a merge queue note was not sent");
            }
        }
    }
}

/// A change the user made from channel `channel_id`'s QUEUE tab: done off
/// the loop, its refusal shown in the chat line when there is one.
pub(crate) fn user_act(
    commands: &tokio::sync::mpsc::Sender<aura_ui::events::UiCommand>,
    channel_id: String,
    action: &str,
    id: Option<&str>,
) {
    let Some(action) = queue_action(action, id) else {
        warn!(%action, "An unknown QUEUE tab action");
        return;
    };
    let commands = commands.clone();
    tokio::spawn(async move {
        let said = match channel_act(&channel_id, action, "the user", None).await {
            None => "this channel's project has no merge queue".to_string(),
            Some(Err(error)) => format!("the queue couldn't be changed: {error}"),
            Some(Ok(Err(refused))) => refused.to_string(),
            Some(Ok(Ok(acted))) => acted.said,
        };
        let shown = crate::event_loop::handlers::system_message(format!("Merge queue: {said}"));
        if commands.send(shown).await.is_err() {
            warn!("The UI is gone; a queue change went unshown");
        }
    });
}

/// The action a QUEUE tab link names.
fn queue_action(action: &str, id: Option<&str>) -> Option<QueueAction> {
    let id = || id.map(aura_exec_merge_queue::EntryId::new);
    Some(match action {
        "requeue" => QueueAction::Requeue { id: id()? },
        "cancel" => QueueAction::Cancel { id: id()? },
        "prioritize" => QueueAction::Prioritize { id: id()? },
        "unpark" => QueueAction::Unpark { id: id()? },
        "hold" => QueueAction::Hold {
            reason: "held from the QUEUE tab".to_string(),
        },
        "resume" => QueueAction::Resume,
        "clear_history" => QueueAction::ClearHistory,
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn queue_tab_links_name_their_actions() {
        assert_eq!(
            queue_action("clear_history", None),
            Some(QueueAction::ClearHistory)
        );
        assert_eq!(queue_action("resume", None), Some(QueueAction::Resume));
        assert_eq!(queue_action("cancel", None), None, "an entry's needs an id");
        assert_eq!(queue_action("empty", None), None);
    }
}
