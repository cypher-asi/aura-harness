//! The hub's merge queues: one per repo, each with its processor, fed by
//! every push an agent makes ([`super::observe`]).
//!
//! ## Invariants
//!
//! - A repo has one queue, one processor and one cloud runner in this
//!   process, keyed by its common git dir, so every worktree of a repo
//!   shares them; a separate clone of it (a common dir of its own, the
//!   same `origin`) shares them too ([`super::repos::queue_repo`]), its
//!   common dir kept as another key of the same queue. The queue's file
//!   lock keeps other processes out.
//! - Queues of the channels' projects that have a queue file are opened
//!   at start, which recovers what a crash left and resumes processing.
//! - A failed merge goes back to the agent that pushed it as an urgent
//!   notice, which starts a turn for it to fix and ship again; every
//!   change goes to the QUEUE tab of each channel on the repo.
//! - What the queue tells an agent about a branch's  is on the
//!   branch's topic: a new push of the branch, its landing or its cancel
//!   drops what still waits in the agent's queue about it.

mod coordinators;
mod feed;
mod journal;
mod open;
mod reports;
pub(crate) mod retarget;
mod stop;
mod watch;
pub(crate) use coordinators::{channel_act, channel_queue, user_act};
pub(crate) use journal::queues_now;
pub(crate) use stop::stop_processors;
pub(crate) use watch::{watch_runner, Watch};

use super::notes::queued_note;
use super::observe::{self, ObservedPush};
use super::pages::{self, Windows};
use super::repos::{
    channel_folders, channels_on, coordinators_on, has_queue_file, project_folders, queue_repo,
    RepoKey,
};
use crate::event_loop::agent_events::AgentUi;
use crate::event_loop::handlers::system_message;
use crate::event_loop::notices::Notice;
use crate::event_loop::programmed;
use crate::event_loop::subagents::{lock, AgentHub};
use aura_core_types::AgentId;
use aura_exec_merge_queue::forge::origin_key;
use aura_exec_merge_queue::{
    Enqueued, HoldKind, MergeQueue, MergeRequest, MergeStatus, Origin, QueueEvent, RepoPaths,
};
use aura_ui::events::ChannelCommand;
use aura_ui::UiCommand;
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Arc;
use tokio::sync::{broadcast, mpsc, Mutex};
use tokio_util::sync::CancellationToken;
use tracing::{info, warn};

/// One repo's queue and what it merges into.
struct RepoQueue {
    queue: MergeQueue,
    /// What it merges into, followed as the repo's target changes
    follower: Arc<aura_exec_merge_queue::TargetFollower>,
    /// Its cloud runner, unless `AURA_QUEUE_RUNNER` is off, the repo
    /// isn't on GitHub or no boxd key is set
    runner: Option<Arc<super::runner::RunnerHook>>,
    /// Its `origin`'s key, which its clones share
    origin: Option<String>,
}

impl RepoQueue {
    /// The branch it merges into now.
    fn target(&self) -> String {
        self.follower.target()
    }

    /// The repo it lands in, as its channels and coordinators are found.
    fn key(&self) -> RepoKey<'_> {
        RepoKey {
            common: &self.queue.repo().common,
            origin: self.origin.as_deref(),
        }
    }
}

/// The open queue of the repo whose common dir is `common`, or of one
/// whose `origin` is `origin`: the repo `common` is a clone of.
fn known(
    queues: &HashMap<PathBuf, Arc<RepoQueue>>,
    common: &std::path::Path,
    origin: Option<&str>,
) -> Option<Arc<RepoQueue>> {
    queues
        .get(common)
        .or_else(|| {
            let origin = origin?;
            queues
                .values()
                .find(|found| found.origin.as_deref() == Some(origin))
        })
        .cloned()
}

/// Every repo's queue.
pub(crate) struct QueueService {
    hub: Arc<AgentHub>,
    commands: mpsc::Sender<UiCommand>,
    quit: CancellationToken,
    queues: Mutex<HashMap<PathBuf, Arc<RepoQueue>>>,
    /// How much history each channel's QUEUE tab shows
    windows: Windows,
    /// The broken target tips reported already, once each
    reported: std::sync::Mutex<std::collections::HashSet<String>>,
    /// What the coordinators are told as entries end
    notes: crate::event_loop::coordinator_view::notify::Notes,
    /// The queues' processors, stopped cleanly at quit
    processors: stop::Processors,
}

/// Start the merge queues: hear every push from now on, and resume the
/// queues the channels' projects have. Does nothing when they were
/// started already in this process.
pub(crate) fn start(
    hub: Arc<AgentHub>,
    commands: mpsc::Sender<UiCommand>,
    quit: CancellationToken,
) {
    let (sink, pushes) = mpsc::unbounded_channel();
    if !observe::install(sink) {
        return;
    }
    let service = QueueService::new(hub, commands, quit);
    // `observe::install` succeeded above, which happens once per process,
    // so this is the first and only set; a second would be a bug.
    if SERVICE.set(Arc::clone(&service)).is_err() {
        warn!("The merge queue service was started twice; the first one stays");
        return;
    }
    tokio::spawn(service.run(pushes));
}

/// The running service, for the channels opened from now on.
static SERVICE: std::sync::OnceLock<Arc<QueueService>> = std::sync::OnceLock::new();

/// Channel `channel_id`'s QUEUE tab reached its end with older merges not
/// shown: send it another page of them.
pub(crate) fn load_older(channel_id: &str) {
    let Some(service) = SERVICE.get() else {
        return;
    };
    service.windows.widen(channel_id);
    show_channel(channel_id);
}

/// Channel `channel_id` opened: send its QUEUE tab its repo's queue, when
/// the repo has one.
pub(crate) fn show_channel(channel_id: &str) {
    let Some(service) = SERVICE.get() else {
        return;
    };
    let service = Arc::clone(service);
    let channel_id = channel_id.to_string();
    tokio::spawn(async move { service.show(&channel_id).await });
}

impl QueueService {
    /// A service with no queue open yet.
    pub(crate) fn new(
        hub: Arc<AgentHub>,
        commands: mpsc::Sender<UiCommand>,
        quit: CancellationToken,
    ) -> Arc<Self> {
        Arc::new(Self {
            hub,
            commands,
            processors: stop::Processors::new(&quit),
            quit,
            queues: Mutex::default(),
            windows: Windows::default(),
            reported: std::sync::Mutex::default(),
            notes: crate::event_loop::coordinator_view::notify::Notes::default(),
        })
    }

    async fn run(self: Arc<Self>, mut pushes: mpsc::UnboundedReceiver<ObservedPush>) {
        self.resume_known().await;
        loop {
            tokio::select! {
                () = self.quit.cancelled() => break,
                push = pushes.recv() => match push {
                    Some(push) => self.take(push).await,
                    None => break,
                },
            }
        }
    }

    /// Open the queues the channels' projects have, recovering them.
    async fn resume_known(self: &Arc<Self>) {
        for folder in project_folders(&self.hub).await {
            let Ok(repo) = RepoPaths::of(&folder).await else {
                continue;
            };
            if has_queue_file(&repo).await {
                if let Err(why) = self.queue_for(repo).await {
                    warn!(folder = %folder.display(), %why, "Could not resume a merge queue");
                }
            }
        }
    }

    /// Send channel `channel_id`'s QUEUE tab its repo's queue, opening the
    /// queue when the repo has one on disk.
    pub(crate) async fn show(self: &Arc<Self>, channel_id: &str) {
        let folders = channel_folders(&self.hub).await;
        let Some((_, folder)) = folders.into_iter().find(|(id, _)| id == channel_id) else {
            return;
        };
        let Ok(repo) = queue_repo(&self.hub, &folder).await else {
            return;
        };
        match self.existing(repo).await {
            Ok(Some(repo_queue)) => self.publish(&repo_queue).await,
            Ok(None) => {}
            Err(why) => warn!(%channel_id, %why, "Could not open a channel's merge queue"),
        }
    }

    /// The queue of `repo`, or of the repo it is a clone of: the one open,
    /// else opened when `repo` has a queue file. `Ok(None)` for neither.
    async fn existing(self: &Arc<Self>, repo: RepoPaths) -> Result<Option<Arc<RepoQueue>>, String> {
        let origin = origin_key(&repo.top).await;
        let found = known(&*self.queues.lock().await, &repo.common, origin.as_deref());
        match found {
            Some(found) => Ok(Some(found)),
            None if has_queue_file(&repo).await => self.queue_for(repo).await.map(Some),
            None => Ok(None),
        }
    }

    /// Queue `observed` in the queue of the repo its agent works in.
    async fn take(self: &Arc<Self>, observed: ObservedPush) {
        let ObservedPush { agent, push } = observed;
        // The agent's next report names the branch, so the todo it closes
        // is done only once the branch lands.
        crate::event_loop::inbox::note_push(&self.hub, agent, &push.branch).await;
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

    /// Drop what waits in `agent`'s queue about `branch`'s entry
    /// ([`super::conflicts::entry_topic`]): its new push makes that stale.
    /// It goes ahead of the new head's warnings, which share the channel.
    fn retire(&self, agent: AgentId, branch: &str) {
        let notice = Notice {
            to: agent,
            shown: String::new(),
            prompt: String::new(),
            inbox: None,
            topic: Some(super::conflicts::entry_topic(branch)),
            urgent: false,
        };
        if self.hub.notices.send(notice).is_err() {
            warn!(%agent, "The loop is gone; stale merge queue notices stay queued");
        }
    }

    /// Record the files entry `id` changes and warn the owners of work it
    /// overlaps, off this task ([`super::overlap`]).
    fn scan_overlaps(&self, repo_queue: &RepoQueue, id: &aura_exec_merge_queue::EntryId) {
        let (hub, queue) = (Arc::clone(&self.hub), repo_queue.queue.clone());
        let (target, id) = (repo_queue.target(), id.clone());
        tokio::spawn(async move {
            super::overlap::scan(&hub, &queue, &target, &id).await;
            super::conflicts::probe_entry(&hub, &queue, &target, &id).await;
        });
    }

    /// The queue of `repo`, opened (and its processor, scan and runner
    /// started) the first time. A clone of a repo whose queue is open gets
    /// that queue, its common dir kept as another key of it: a repo never
    /// gets a second queue, nor its runner a second start.
    async fn queue_for(self: &Arc<Self>, repo: RepoPaths) -> Result<Arc<RepoQueue>, String> {
        let mut queues = self.queues.lock().await;
        if let Some(found) = queues.get(&repo.common) {
            return Ok(Arc::clone(found));
        }
        let origin = origin_key(&repo.top).await;
        if let Some(found) = known(&queues, &repo.common, origin.as_deref()) {
            info!(
                clone = %repo.top.display(),
                repo = %found.queue.repo().top.display(),
                "A clone shares its repo's merge queue; a queue file of its own is left as it is"
            );
            queues.insert(repo.common.clone(), Arc::clone(&found));
            return Ok(found);
        }
        let (repo_queue, forge) = open::open_queue(repo.clone(), origin).await?;
        queues.insert(repo.common.clone(), Arc::clone(&repo_queue));
        drop(queues);
        journal::opened(&repo_queue);
        // Recovery's failures come back as events once it holds the lock.
        self.spawn_processor(&repo_queue);
        if let Some(forge) = forge {
            self.spawn_scan(&repo_queue, forge);
        }
        self.spawn_runner(&repo_queue);
        self.publish(&repo_queue).await;
        Ok(repo_queue)
    }

    /// Scan the repo's open PRs on GitHub for pushes its queue never heard
    /// of, now and every few minutes ([`super::scan`]).
    fn spawn_scan(
        &self,
        repo_queue: &RepoQueue,
        forge: Arc<dyn aura_exec_merge_queue::forge::Forge>,
    ) {
        let job = super::scan::ScanJob {
            hub: Arc::clone(&self.hub),
            queue: repo_queue.queue.clone(),
            forge,
            target: Arc::clone(&repo_queue.follower),
            runner: repo_queue.runner.clone(),
        };
        tokio::spawn(super::scan::run(job, self.quit.child_token()));
    }

    /// Start `repo_queue`'s cloud runner and poll it, when it has one
    /// ([`super::runner`]).
    fn spawn_runner(&self, repo_queue: &RepoQueue) {
        let Some(runner) = repo_queue.runner.clone() else {
            return;
        };
        let job = super::runner::PollJob {
            agents: Arc::clone(&self.hub),
            queue: repo_queue.queue.clone(),
            target: Arc::clone(&repo_queue.follower),
            top: repo_queue.queue.repo().top.clone(),
            quit: self.quit.child_token(),
        };
        let following =
            Arc::clone(&runner).follow_live(repo_queue.queue.clone(), self.quit.child_token());
        tokio::spawn(following);
        tokio::spawn(runner.run(job));
    }

    fn spawn_processor(self: &Arc<Self>, repo_queue: &Arc<RepoQueue>) {
        let queue = repo_queue.queue.clone();
        let events = queue.subscribe();
        self.processors.spawn(queue);
        tokio::spawn(Arc::clone(self).watch(Arc::clone(repo_queue), events));
        self.spawn_feed(repo_queue);
    }

    /// Follow `repo_queue`'s changes into the QUEUE tabs and back to the
    /// agents whose merges ended.
    async fn watch(
        self: Arc<Self>,
        repo_queue: Arc<RepoQueue>,
        mut events: broadcast::Receiver<QueueEvent>,
    ) {
        loop {
            let running = feed::has_running(&repo_queue.queue).await;
            let event = tokio::select! {
                () = self.quit.cancelled() => return,
                () = runner_changed(repo_queue.runner.as_deref()) => {
                    self.publish(&repo_queue).await;
                    continue;
                }
                // A run that went silent sends nothing: look again.
                () = tokio::time::sleep(feed::REFRESH), if running => {
                    self.publish(&repo_queue).await;
                    continue;
                }
                event = events.recv() => event,
            };
            match event {
                Ok(QueueEvent::Finished(entry)) => {
                    journal::finished(&repo_queue, &entry);
                    self.hub
                        .workflows
                        .live
                        .send_event(crate::event_loop::workflows::AppEvent::merge(&entry));
                    self.send_back(&entry, &repo_queue.target());
                    if entry.status == MergeStatus::Merged {
                        // The target moved: re-probe what is queued.
                        let (hub, queue) = (Arc::clone(&self.hub), repo_queue.queue.clone());
                        super::conflicts::spawn_probe(hub, queue, repo_queue.target());
                    }
                }
                Ok(QueueEvent::Held { entry, hold }) => {
                    journal::held(&repo_queue, &entry, &hold);
                    self.tell_held(&entry, &hold).await;
                    if hold.kind == HoldKind::TargetBroken {
                        self.report_broken(&repo_queue, &hold).await;
                    }
                }
                Ok(QueueEvent::Changed) | Err(broadcast::error::RecvError::Lagged(_)) => {}
                Err(broadcast::error::RecvError::Closed) => return,
            }
            self.publish(&repo_queue).await;
            self.tell_coordinators(&repo_queue).await;
        }
    }

    /// Send `repo_queue` to the QUEUE tab of every channel on its repo,
    /// each as much of its history as the tab shows, with where its cloud
    /// runner lands merges.
    async fn publish(&self, repo_queue: &RepoQueue) {
        let queue = &repo_queue.queue;
        let channels = channels_on(&self.hub, repo_queue.key()).await;
        let mut views = pages::views(queue, &repo_queue.target(), channels, &self.windows).await;
        let runner = repo_queue.runner.as_ref().map(|runner| runner.line());
        let heard = repo_queue
            .runner
            .as_ref()
            .and_then(|runner| runner.heard_at());
        for (_, view) in &mut views {
            view.runner.clone_from(&runner);
            view.runner_heard = heard;
        }
        let members_changed = programmed::publish_runner(
            &self.commands,
            &super::runner::update_of(queue.repo(), repo_queue.runner.as_deref()),
            &views,
        )
        .await;
        for (channel_id, queue) in views {
            let command = UiCommand::Channel(ChannelCommand::SetMergeQueue { channel_id, queue });
            if self.commands.send(command).await.is_err() {
                // The UI closed: no tab is left to show it to.
                return;
            }
        }
        if members_changed {
            crate::event_loop::channels::send_channels(&self.hub).await;
        }
    }
}

/// Until what the QUEUE tab says of `runner` changed; never, without one.
async fn runner_changed(runner: Option<&super::runner::RunnerHook>) {
    match runner {
        Some(runner) => runner.changed().await,
        None => std::future::pending().await,
    }
}

/// Who `agent` is, for its queue entries: its code where it has one.
pub(super) fn origin_of(hub: &AgentHub, agent: AgentId) -> Origin {
    let agent_name = lock(&hub.registry)
        .find(agent)
        .map(|found| super::scan::owner_label(found.code.as_deref(), &found.name));
    let channel = hub
        .channels
        .as_ref()
        .and_then(|store| store.channel_of(&agent).ok().flatten());
    Origin {
        agent: Some(agent.to_hex()),
        agent_name,
        channel,
        found_on_github: false,
    }
}
