//! Each queue's live feed into its QUEUE tabs ([`super::super::live`]):
//! a line, a status or a test count goes to every channel on the repo as
//! it happens; a step that begins or a run that ends changes the queue,
//! so the whole queue is sent again.
//!
//! The channels on the repo are found again at most every
//! [`CHANNELS_EVERY`], and whenever the whole queue goes out: finding
//! them asks git about each channel's folder, too much for every line.

use super::super::live::update_of;
use super::super::repos::channels_on;
use super::{QueueService, RepoQueue};
use aura_exec_merge_queue::LiveEvent;
use aura_ui::events::{ChannelCommand, LiveUpdate};
use aura_ui::UiCommand;
use std::sync::Arc;
use std::time::{Duration, Instant};
use tokio::sync::broadcast;

/// How long the channels on a repo are taken as known.
const CHANNELS_EVERY: Duration = Duration::from_secs(30);

/// The channels a feed's events go to, and when they were found.
#[derive(Default)]
struct Audience {
    channels: Vec<String>,
    found: Option<Instant>,
}

impl QueueService {
    /// Follow `repo_queue`'s live feed into its QUEUE tabs, and its
    /// landings into the release feed, until quit.
    pub(super) fn spawn_feed(self: &Arc<Self>, repo_queue: &Arc<RepoQueue>) {
        let (_, events) = repo_queue.queue.feed().subscribe();
        tokio::spawn(Arc::clone(self).follow_feed(Arc::clone(repo_queue), events));
        crate::event_loop::release_feed::hook::spawn(
            crate::event_loop::release_feed::hook::FeedJob {
                hub: Arc::clone(&self.hub),
                commands: self.commands.clone(),
                queue: repo_queue.queue.clone(),
                target: repo_queue.target(),
                origin: repo_queue.origin.clone(),
                quit: self.quit.child_token(),
            },
        );
    }

    async fn follow_feed(
        self: Arc<Self>,
        repo_queue: Arc<RepoQueue>,
        mut events: broadcast::Receiver<LiveEvent>,
    ) {
        let mut audience = Audience::default();
        loop {
            let event = tokio::select! {
                () = self.quit.cancelled() => return,
                event = events.recv() => event,
            };
            let update = match event {
                Ok(event) => update_of(&event).map(|update| (event.id.to_string(), update)),
                Err(broadcast::error::RecvError::Lagged(_)) => None,
                Err(broadcast::error::RecvError::Closed) => return,
            };
            match update {
                Some((entry_id, update)) => {
                    let channels = self.audience(&repo_queue, &mut audience, false).await;
                    if !self.send_live(channels, &entry_id, &update).await {
                        return;
                    }
                }
                None => {
                    self.audience(&repo_queue, &mut audience, true).await;
                    self.publish(&repo_queue).await;
                }
            }
        }
    }

    /// The channels on `repo_queue`'s repo: found again when `fresh` is
    /// asked for or they are older than [`CHANNELS_EVERY`].
    async fn audience<'a>(
        &self,
        repo_queue: &RepoQueue,
        audience: &'a mut Audience,
        fresh: bool,
    ) -> &'a [String] {
        let stale = audience
            .found
            .is_none_or(|at| at.elapsed() >= CHANNELS_EVERY);
        if fresh || stale {
            audience.channels = channels_on(&self.hub, repo_queue.key()).await;
            audience.found = Some(Instant::now());
        }
        &audience.channels
    }

    /// Send `update` of entry `entry_id` to `channels`; `false` once the
    /// UI is gone.
    async fn send_live(&self, channels: &[String], entry_id: &str, update: &LiveUpdate) -> bool {
        for channel_id in channels {
            let command = UiCommand::Channel(ChannelCommand::MergeLive {
                channel_id: channel_id.clone(),
                entry_id: entry_id.to_string(),
                update: update.clone(),
            });
            if self.commands.send(command).await.is_err() {
                return false;
            }
        }
        true
    }
}

/// How often a queue with a merge waiting or under test is published
/// while nothing changes, so a run gone silent reads as quiet, then
/// stuck, and an entry next in line with no run says so and why
/// ([`super::super::stall`]).
pub(super) const REFRESH: std::time::Duration = std::time::Duration::from_secs(30);

/// Whether `queue` has a merge waiting or under test.
pub(super) async fn has_open(queue: &aura_exec_merge_queue::MergeQueue) -> bool {
    queue.entries().await.iter().any(|entry| {
        matches!(
            entry.status,
            aura_exec_merge_queue::MergeStatus::Running
                | aura_exec_merge_queue::MergeStatus::Queued
        )
    })
}
