//! The event loop proper: what arrives, handled one at a time, each
//! timed ([`super::timing`]), and the inbox saved after each.

use super::power_stop::LoopEnd;
use super::*;
use std::time::Instant;

/// The stall sweep's timer: its first tick a sweep from now. A loop busy
/// past a sweep runs one late sweep, not a burst of them: strikes count
/// minutes, and a burst would count several at once.
fn sweep_timer() -> tokio::time::Interval {
    let first_sweep = tokio::time::Instant::now() + stalls::SWEEP_EVERY;
    let mut sweeps = tokio::time::interval_at(first_sweep, stalls::SWEEP_EVERY);
    sweeps.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    sweeps
}

/// One thing that reached the loop.
enum Arrived {
    PlanUsage,
    Sweep,
    Done(Box<WorkDone>),
    CloudEnded(cloud::Ended),
    CloudConnected(Option<Arc<crate::cloud::CloudHub>>),
    SpawnFinished,
    Completion(Transaction),
    Notice(notices::Notice),
    Mail(mail::MailItem),
    Link(auth::LinkOutcome),
    Picker(super::model_tools::PickerAsk),
    Ui(UiEvent),
    /// A coordinator's ask of a member's cloud machine
    Machine(coordinator_view::machines::MachineAsk),
    /// A coordinator's ask of its members
    Member(coordinator_view::members::MemberAsk),
    /// A sign-in fix asked for, or done checking and pushing
    SignIn(coordinator_view::sign_in::SignInMsg),
    /// The next wave of held members is due
    WaveDue,
    /// The next agent a restart brings back may start
    PaceDue,
    /// The agent lists asked for within their interval are due
    ListsDue,
    /// The loop's paced inbox save is due
    SaveDue,
    /// A window gathering a coordinator's messages is over
    GatherDue,
    /// Lines of held members waited their window
    HeldDue,
    /// A new channel's repo set-up ended
    RepoSetUp(Box<channels::SetUpDone>),
    /// A message's files were staged, off the loop
    Staged(Box<uploads::staging::Staged>),
    /// Time for startup's next step: nothing else waited
    Startup,
}

impl Arrived {
    fn updates_usage(&self) -> bool {
        matches!(
            self,
            Self::Done(_)
                | Self::Link(_)
                | Self::Ui(
                    UiEvent::SelectAgent(_)
                        | UiEvent::FocusAgent(_)
                        | UiEvent::SelectModel(_)
                        | UiEvent::CreateAgent(_)
                        | UiEvent::Unlink(_)
                )
        )
    }

    /// What the timings call it.
    const fn kind(&self) -> &'static str {
        match self {
            Self::Sweep => "stall sweep",
            Self::PlanUsage => "plan usage",
            Self::Done(_) => "work done",
            Self::CloudEnded(_) => "cloud turn ended",
            Self::CloudConnected(_) => "cloud connected",
            Self::SpawnFinished => "spawn finished",
            Self::Completion(_) => "command completed",
            Self::Notice(notice) if notice.inbox.is_some() => "inbox message",
            Self::Notice(_) => "notice",
            Self::Mail(_) => "mail view",
            Self::Link(_) => "sign-in link",
            Self::Picker(_) => "model picker",
            Self::Ui(_) => "ui event",
            Self::Machine(_) => "machine ask",
            Self::Member(_) => "member ask",
            Self::SignIn(_) => "sign-in fix",
            Self::WaveDue => "held members wave",
            Self::PaceDue => "restart pace",
            Self::ListsDue => "agent lists",
            Self::SaveDue => "inbox save",
            Self::GatherDue => "gathered messages",
            Self::HeldDue => "held members",
            Self::RepoSetUp(_) => "channel repo set up",
            Self::Staged(_) => "attachments staged",
            Self::Startup => "startup step",
        }
    }
}

/// What the loop waits on besides its state and inbox.
struct Waits {
    hub: Arc<AgentHub>,
    cloud_ended: mpsc::UnboundedReceiver<cloud::Ended>,
    picker: mpsc::UnboundedReceiver<super::model_tools::PickerAsk>,
    machine_asks: mpsc::UnboundedReceiver<coordinator_view::machines::MachineAsk>,
    member_asks: mpsc::UnboundedReceiver<coordinator_view::members::MemberAsk>,
    sign_in: mpsc::UnboundedReceiver<coordinator_view::sign_in::SignInMsg>,
    repo_setups: mpsc::UnboundedReceiver<channels::SetUpDone>,
    staged: mpsc::UnboundedReceiver<uploads::staging::Staged>,
    sweeps: tokio::time::Interval,
    usage: tokio::time::Interval,
}

impl Waits {
    fn new(state: &mut LoopState<'_>) -> Self {
        let hub = Arc::clone(&state.hub);
        // Taken once; a loop run again hears none (none runs twice).
        fn none<T>() -> mpsc::UnboundedReceiver<T> {
            mpsc::unbounded_channel().1
        }
        let (sender, picker) = mpsc::unbounded_channel();
        *subagents::lock(&hub.loop_work.picker) = Some(sender);
        Self {
            picker,
            cloud_ended: state.cloud.take_ended(),
            machine_asks: hub.coordinated.machines.take_asks().unwrap_or_else(none),
            member_asks: hub.coordinated.members.take_asks().unwrap_or_else(none),
            sign_in: hub.coordinated.sign_in.take().unwrap_or_else(none),
            repo_setups: hub.loop_work.repo_setups.take().unwrap_or_else(none),
            staged: hub.loop_work.staging.take().unwrap_or_else(none),
            sweeps: sweep_timer(),
            usage: {
                let mut timer = tokio::time::interval(std::time::Duration::from_secs(3));
                timer.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
                timer
            },
            hub,
        }
    }
}

/// What reaches the loop next; `None` when the UI quit or went away. A
/// UI event already waiting goes first: the user waits to see what they
/// did. Otherwise the first to arrive, picked at random among those
/// waiting so that none starves, and a startup step when nothing waits.
async fn next_arrival(
    state: &mut LoopState<'_>,
    inbox: &mut Inbox,
    waits: &mut Waits,
    startup: &startup::Startup,
) -> Option<Arrived> {
    match state.events.try_recv() {
        Ok(event) => return Some(Arrived::Ui(event)),
        Err(mpsc::error::TryRecvError::Disconnected) => return None,
        Err(mpsc::error::TryRecvError::Empty) => {}
    }
    let hub = &waits.hub;
    let startup_ready = startup.may_run(state);
    let arrived = tokio::select! {
        _ = waits.sweeps.tick() => Arrived::Sweep,
        _ = waits.usage.tick() => Arrived::PlanUsage,
        Some(done) = inbox.done_rx.recv() => Arrived::Done(Box::new(done)),
        Some(ended) = waits.cloud_ended.recv() => Arrived::CloudEnded(ended),
        hub = state.cloud.connected() => Arrived::CloudConnected(hub),
        Some(ask) = waits.picker.recv() => Arrived::Picker(ask),
        Some(ask) = waits.machine_asks.recv() => Arrived::Machine(ask),
        Some(ask) = waits.member_asks.recv() => Arrived::Member(ask),
        Some(msg) = waits.sign_in.recv() => Arrived::SignIn(msg),
        Some(done) = waits.repo_setups.recv() => Arrived::RepoSetUp(Box::new(done)),
        Some(staged) = waits.staged.recv() => Arrived::Staged(Box::new(staged)),
        () = hub.recovery.wave_due() => Arrived::WaveDue,
        () = hub.restart_pace.due() => Arrived::PaceDue,
        () = hub.spawn_finished.notified() => Arrived::SpawnFinished,
        Some(tx) = inbox.process_completions.recv() => Arrived::Completion(tx),
        Some(notice) = inbox.notice_rx.recv() => Arrived::Notice(notice),
        Some(item) = inbox.mail_rx.recv() => Arrived::Mail(item),
        Some(outcome) = inbox.link_rx.recv() => Arrived::Link(outcome),
        () = hub.loop_work.lists.due() => Arrived::ListsDue,
        () = hub.loop_work.saves.due() => Arrived::SaveDue,
        () = hub.loop_work.gather.due() => Arrived::GatherDue,
        () = hub.coordinated.troubles.due() => Arrived::HeldDue,
        () = inbox.quit.cancelled() => return None,
        event = state.events.recv() => Arrived::Ui(event?),
        () = std::future::ready(()), if startup_ready => Arrived::Startup,
    };
    Some(arrived)
}

/// Handle what arrives until the UI quits or goes away, running
/// `startup`'s steps while no UI event waits. Returns how it ended: a
/// UI that went away counts as a quit.
pub(super) async fn run_loop(
    state: &mut LoopState<'_>,
    inbox: &mut Inbox,
    startup: &mut startup::Startup,
) -> LoopEnd {
    let hub = Arc::clone(&state.hub);
    super::workflows::start_scheduler(state);
    super::auth::sync_router_token(state).await;
    cloud::restore_owner(state);
    let mut waits = Waits::new(state);
    let mut readings = Vec::new();
    let mut grok = plan_usage::GrokPoll::default();
    loop {
        let Some(arrived) = next_arrival(state, inbox, &mut waits, startup).await else {
            return LoopEnd::Quit;
        };
        if matches!(arrived, Arrived::Startup) {
            let started = Instant::now();
            crate::app_log::swarm::loop_began("startup step");
            startup.run_next(state).await;
            hub.loop_work
                .timings
                .record("startup step", started.elapsed());
            continue;
        }
        if matches!(arrived, Arrived::PlanUsage) {
            grok.tick(state);
            plan_usage::sync(state, &mut readings).await;
            continue;
        }
        let updates_usage = arrived.updates_usage();
        let kind = arrived.kind();
        let saves = !matches!(arrived, Arrived::SaveDue);
        let started = Instant::now();
        crate::app_log::swarm::loop_began(kind);
        let end = handle(state, inbox, arrived, startup).await;
        hub.loop_work.timings.record(kind, started.elapsed());
        if let Some(end) = end {
            return end;
        }
        if updates_usage {
            plan_usage::sync(state, &mut readings).await;
        }
        // A due save saved already; saving after it again would only
        // make the next one due.
        factory::review::sync_ui(state).await;
        if saves {
            let started = Instant::now();
            crate::app_log::swarm::loop_began("inbox save");
            inbox::save_paced(state).await;
            hub.loop_work
                .timings
                .record("inbox save", started.elapsed());
        }
    }
}

/// The minute's sweep: the agents' ZID token renewed well before it runs
/// out, then stalls, retries and refreshes.
async fn sweep(state: &mut LoopState<'_>) {
    super::auth::sync_router_token(state).await;
    cloud::restore_owner(state);
    agents::retry_finished(state).await;
    stalls::sweep(state).await;
    keep_going::sweep(state).await;
    recover::tick(state).await;
    local_git::refresh(state).await;
    super::channel_target::refresh(&state.hub);
}

/// Handle `arrived`. Returns how the loop ends, when it is to stop.
async fn handle(
    state: &mut LoopState<'_>,
    inbox: &Inbox,
    arrived: Arrived,
    startup: &startup::Startup,
) -> Option<LoopEnd> {
    match arrived {
        Arrived::Sweep => sweep(state).await,
        Arrived::PlanUsage => {}
        Arrived::Done(done) => handle_work_done(state, *done).await,
        Arrived::CloudEnded(ended) => cloud::handle_ended(state, ended).await,
        Arrived::CloudConnected(hub) => {
            cloud::finish_connection(state, hub, startup.resume_pending()).await;
        }
        Arrived::Picker(ask) => ask.handle(state).await,
        Arrived::Machine(ask) => cloud::handle_machine_ask(state, ask).await,
        Arrived::Member(ask) => agents::handle_member_ask(state, ask).await,
        Arrived::SignIn(msg) => recover::resync::handle(state, msg).await,
        Arrived::WaveDue => recover::wave_due(state).await,
        Arrived::PaceDue => restart_pace::start_next(state).await,
        Arrived::SpawnFinished => {
            state.park_finished_spawns().await;
            // A sub-agent whose report reached its parent goes now.
            agents::retry_finished(state).await;
            agents::send_agent_list(state).await;
        }
        Arrived::Completion(tx) => handle_completion(state, tx).await,
        Arrived::Notice(notice) => notices::handle_notice(state, notice).await,
        Arrived::Mail(item) => forward_mail(state, item).await,
        Arrived::Link(outcome) => auth::handle_link_outcome(state, outcome).await,
        Arrived::ListsDue => {
            if state.hub.loop_work.lists.take_due() {
                state.hub.send_agent_list_now().await;
            }
        }
        Arrived::SaveDue => inbox::save_due(state),
        Arrived::GatherDue => gather::start_due(state).await,
        Arrived::HeldDue => coordinator_view::troubles::flush_due(state).await,
        Arrived::RepoSetUp(done) => channels::handle_repo_set_up(state, *done).await,
        Arrived::Staged(staged) => uploads::staging::arrived(state, *staged).await,
        // Run by the loop itself, with its own `startup`.
        Arrived::Startup => {}
        Arrived::Ui(event) => {
            state.hub.loop_work.timings.arrived(&event);
            // The user waits to see what they did: lists go at once.
            let hub = Arc::clone(&state.hub);
            hub.loop_work.lists.set_urgent(true);
            let end = handle_ui_event(state, event, &inbox.link_tx).await;
            hub.loop_work.lists.set_urgent(false);
            return end;
        }
    }
    None
}

/// Pass mail on to the INBOX tab, asking for its thread's title when it
/// is the thread's first.
async fn forward_mail(state: &LoopState<'_>, item: mail::MailItem) {
    if let Some(sender) = item.title_from {
        state
            .hub
            .title_thread(sender, item.view.thread_id.clone(), item.view.text.clone());
    }
    mail::forward(state.commands, item.view).await;
}
