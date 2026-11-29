//! What the merge queue service gives channel coordinators: the queue of
//! their channel's repo, read-only ([`channel_queue`]), and a notice as
//! entries land, fail or park ([`QueueService::tell_coordinators`]).

use super::{channel_folders, coordinators_on, has_queue_file, QueueService, RepoQueue, SERVICE};
use crate::event_loop::coordinator_view::notify::{notice_text, GATHER};
use crate::event_loop::notices::Notice;
use aura_exec_merge_queue::{QueuePage, RepoPaths};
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

impl QueueService {
    /// `repo_queue` moved: line up what landed, failed or parked for the
    /// coordinators of the channels on its repo, and send it to them
    /// once [`GATHER`] has passed.
    pub(super) async fn tell_coordinators(self: &Arc<Self>, repo_queue: &RepoQueue) {
        let common = repo_queue.queue.repo().common.clone();
        let entries = repo_queue.queue.entries().await;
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
