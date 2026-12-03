//! The hub's merge queues: one per repo, each with its processor, fed by
//! every push an agent makes ([`super::observe`]).
//!
//! ## Invariants
//!
//! - A repo has one queue and one processor in this process, keyed by
//!   its common git dir, so every worktree path of a repo shares them.
//!   A separate clone of a GitHub repo that has a queue (its own common
//!   dir, the same `origin`) shares that queue too: each queue starts its
//!   own cloud runner, and every start claims the runner's machine anew,
//!   which revokes the token any other queue's link to it holds. The
//!   queue's file lock keeps other processes out.
//! - Queues of the channels' projects that have a queue file are opened
//!   at start, which recovers what a crash left and resumes processing.
//! - A failed merge goes back to the agent that pushed it as an urgent
//!   notice, which starts a turn for it to fix and ship again; every
//!   change goes to the QUEUE tab of each channel on the repo.
//! - What the queue tells an agent about a branch's entry is on the
//!   branch's topic: a new push of the branch, its landing or its cancel
//!   drops what still waits in the agent's queue about it.

mod coordinators;
mod journal;
mod reports;
pub(crate) use coordinators::{channel_act, channel_queue, user_act};
pub(crate) use journal::queues_now;

use super::notes::queued_note;
use super::observe::{self, ObservedPush};
use super::pages::{self, Windows};
use super::repos::{
    channel_folders, channels_on, coordinators_on, forge_of, has_queue_file, project_clone_of,
    project_folders,
};
use crate::event_loop::agent_events::AgentUi;
use crate::event_loop::channels::system;
use crate::event_loop::handlers::system_message;
use crate::event_loop::notices::Notice;
use crate::event_loop::subagents::{lock, AgentHub};
use aura_core_types::AgentId;
use aura_exec_merge_queue::forge::{origin_slug, RepoSlug};
use aura_exec_merge_queue::{
    Enqueued, GitIntegrator, HoldKind, Limits, MergeQueue, MergeRequest, MergeStatus, Origin,
    QueueConfig, QueueEvent, RepoPaths,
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
    target: String,
    /// The GitHub repo its `origin` is, when it is on github.com
    slug: Option<RepoSlug>,
    /// Its cloud runner, unless `AURA_QUEUE_RUNNER` is off, the repo
    /// isn't on GitHub or no boxd key is set
    runner: Option<Arc<super::runner::RunnerHook>>,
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
        let Ok(repo) = RepoPaths::of(&folder).await else {
            return;
        };
        let known = self.queues.lock().await.get(&repo.common).cloned();
        let repo_queue = match known {
            Some(found) => found,
            None if has_queue_file(&repo).await => match self.queue_for(repo).await {
                Ok(opened) => opened,
                Err(why) => {
                    warn!(%channel_id, %why, "Could not open a channel's merge queue");
                    return;
                }
            },
            None => return,
        };
        self.publish(&repo_queue).await;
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
            let repo = RepoPaths::of(&folder).await.map_err(|e| e.to_string())?;
            let repo = self.repo_for_push(repo).await;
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
            Ok::<_, String>(queued_note(&branch, &repo_queue.target, &enqueued))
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

    /// The repo whose queue a push made in `repo` goes to: `repo`, unless
    /// it has no queue yet and is a separate clone of a channel project's
    /// repo ([`project_clone_of`]), whose queue it then shares.
    async fn repo_for_push(&self, repo: RepoPaths) -> RepoPaths {
        if self.queues.lock().await.contains_key(&repo.common) {
            return repo;
        }
        project_clone_of(&self.hub, &repo).await.unwrap_or(repo)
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
        let (target, id) = (repo_queue.target.clone(), id.clone());
        tokio::spawn(async move {
            super::overlap::scan(&hub, &queue, &target, &id).await;
            super::conflicts::probe_entry(&hub, &queue, &target, &id).await;
        });
    }

    /// The queue of `repo`, opened (and its processor started) the first
    /// time; the open queue of the same GitHub repo when `repo` is a
    /// separate clone of it.
    async fn queue_for(self: &Arc<Self>, repo: RepoPaths) -> Result<Arc<RepoQueue>, String> {
        let mut queues = self.queues.lock().await;
        if let Some(found) = queues.get(&repo.common) {
            return Ok(Arc::clone(found));
        }
        let slug = origin_slug(&repo.top).await;
        if let Some(found) = open_on(&queues, slug.as_ref()) {
            info!(clone = %repo.top.display(), repo = %found.queue.repo().top.display(), "A clone of a repo with a merge queue shares its queue");
            return Ok(Arc::clone(found));
        }
        // The target as committed on main, so every worktree agrees; the
        // checks come from each entry's target commit, not this folder.
        let target = aura_exec_merge_queue::resolve_target(&repo.top).await;
        let config = QueueConfig::unchecked(&target);
        let mut integrator = GitIntegrator::new(repo.clone(), config.clone());
        let forge = slug.as_ref().map(forge_of);
        if let Some(forge) = &forge {
            integrator = super::repos::on_github(integrator, forge);
        }
        // Each merge commit credits its agent and the user, as local
        // agents' own commits do.
        integrator = integrator.with_credit(Arc::new(|code: Option<&str>| {
            crate::integrations::get()?.local_credit(code)
        }));
        // A cloud runner lands a repo on GitHub; any other lands here.
        let runner = match &forge {
            Some(forge) => super::runner::RunnerHook::from_env(&repo, Arc::clone(forge) as _).await,
            None => None,
        };
        if let Some(runner) = &runner {
            integrator = integrator.with_lease(runner.lease());
        }
        let integrator = Arc::new(integrator);
        let queue = MergeQueue::open(repo.clone(), integrator, Limits::default())
            .await
            .map_err(|e| e.to_string())?;
        info!(repo = %repo.top.display(), target = %config.target, "Merge queue opened");
        let repo_queue = Arc::new(RepoQueue {
            queue,
            target: config.target,
            slug,
            runner,
        });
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
            target: repo_queue.target.clone(),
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
            target: repo_queue.target.clone(),
            top: repo_queue.queue.repo().top.clone(),
            quit: self.quit.child_token(),
        };
        tokio::spawn(runner.run(job));
    }

    fn spawn_processor(self: &Arc<Self>, repo_queue: &Arc<RepoQueue>) {
        let queue = repo_queue.queue.clone();
        let events = queue.subscribe();
        let cancel = self.quit.child_token();
        tokio::spawn(async move { queue.run(cancel).await });
        tokio::spawn(Arc::clone(self).watch(Arc::clone(repo_queue), events));
    }

    /// Follow `repo_queue`'s changes into the QUEUE tabs and back to the
    /// agents whose merges ended.
    async fn watch(
        self: Arc<Self>,
        repo_queue: Arc<RepoQueue>,
        mut events: broadcast::Receiver<QueueEvent>,
    ) {
        loop {
            let event = tokio::select! {
                () = self.quit.cancelled() => return,
                () = runner_changed(repo_queue.runner.as_deref()) => {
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
                    self.send_back(&entry, &repo_queue.target);
                    if entry.status == MergeStatus::Merged {
                        // The target moved: re-probe what is queued.
                        let (hub, queue) = (Arc::clone(&self.hub), repo_queue.queue.clone());
                        super::conflicts::spawn_probe(hub, queue, repo_queue.target.clone());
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
        let channels = channels_on(&self.hub, &queue.repo().common).await;
        let views = pages::views(queue, &repo_queue.target, channels, &self.windows).await;
        let runner = repo_queue.runner.as_ref().map(|runner| runner.line());
        let says = repo_queue.runner.as_ref().map(|runner| runner.says());
        let mut members_changed = false;
        for (channel_id, mut view) in views {
            view.runner.clone_from(&runner);
            let row = system::runner_row(&channel_id, &view, says.as_ref());
            members_changed |= system::set_runner(&channel_id, row);
            let command = UiCommand::Channel(ChannelCommand::SetMergeQueue {
                channel_id,
                queue: view,
            });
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

/// The open queue of `queues` on the GitHub repo `slug`, if any.
fn open_on<'a>(
    queues: &'a HashMap<PathBuf, Arc<RepoQueue>>,
    slug: Option<&RepoSlug>,
) -> Option<&'a Arc<RepoQueue>> {
    let slug = slug?;
    queues
        .values()
        .find(|open| open.slug.as_ref() == Some(slug))
}

/// Until what the QUEUE tab says of `runner` changed; never, without one.
async fn runner_changed(runner: Option<&super::runner::RunnerHook>) {
    match runner {
        Some(runner) => runner.changed().await,
        None => std::future::pending().await,
    }
}

/// Who `agent` is, for its queue entries.
pub(super) fn origin_of(hub: &AgentHub, agent: AgentId) -> Origin {
    let agent_name = lock(&hub.registry)
        .find(agent)
        .map(|found| found.name.clone());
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
