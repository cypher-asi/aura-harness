use super::recall_home::{recall, Recall};
use super::*;

/// The footer switch, `/cloud` and `/local`.
pub(in crate::event_loop) async fn handle_set_placement(
    state: &mut LoopState<'_>,
    agent_hex: &str,
    placement: PlacementView,
) {
<<<<<<< upstream
    let agent = state.agent_or_active(agent_hex);
    if placement == PlacementView::Local && state.cloud.connecting() {
        super::local_fallback::handle(state, agent, false).await;
        return;
    }
=======
    let agent = if agent_hex.is_empty() {
        state.active
    } else if let Ok(agent) = AgentId::from_hex(agent_hex) {
        agent
    } else {
        state.cloud.shared.publish_now();
        return;
    };
>>>>>>> feature
    if let Some(root) = state.cloud.machine_root(agent) {
        // The switch showed a move when it was clicked; put it right.
        state.cloud.shared.publish_now();
        let note = spawned_on_machine(state, agent, root);
        system(state, agent, note).await;
        return;
    }
    if turned_down(state, agent).await {
        return;
    }
    // A known-local member needs no cloud credentials to stay local. Check
    // before taking the mark: runs_here deliberately excludes moving agents.
    if matches!(placement, PlacementView::Local) && state.cloud.runs_here(agent).await {
        state.cloud.shared.publish_now();
        if let Err(note) = remember_destination(&state.hub, agent, placement) {
            system(state, agent, note).await;
        }
        return;
    }
    move_agent(state, agent, placement).await;
}

async fn move_agent(state: &mut LoopState<'_>, agent: AgentId, placement: PlacementView) {
    // A move shows from the moment it's asked for, connecting included.
    let mark = MoveMark::take(&state.cloud.shared, agent);
    let placed = state.cloud.hub().is_some_and(|hub| hub.is_placed(agent));
    let console = (matches!(placement, PlacementView::Cloud) && !placed).then(|| {
        BootConsoleUi::new(AgentUi::new(state.commands.clone(), agent), BootKind::Move)
            .about(&state.hub)
            .cause("user")
    });
    let hub = match connect(state, console.as_ref()).await {
        Ok(hub) => hub,
        Err(err) => {
            refuse(state, console.as_ref(), agent, err).await;
            return;
        }
    };
    if let Some(refusal) = foreign_owner(state, &hub, agent) {
        refuse(state, console.as_ref(), agent, refusal).await;
        return;
    }
    if matches!(placement, PlacementView::Cloud) == hub.is_placed(agent) {
        let saved = remember_destination(&state.hub, agent, placement);
        if let Some(console) = console {
            let ok = saved.is_ok();
            let note = saved
                .err()
                .unwrap_or_else(|| "This agent already runs in the cloud.".into());
            console.end(ok, note).await;
        } else if let Err(note) = saved {
            system(state, agent, note).await;
        }
        return;
    }
    match placement {
        PlacementView::Cloud => {
            let Some(console) = console else { return };
            move_to_cloud(state, hub, agent, console, mark).await;
        }
        PlacementView::Local => {
            recall(state, &hub, agent, Recall::Move, mark);
        }
    }
}

/// Turn down a move of `agent` while it works or is already moving.
/// Returns whether it was turned down.
pub(super) async fn turned_down(state: &LoopState<'_>, agent: AgentId) -> bool {
    let busy = state.hub.is_running(agent) || state.cloud.is_running(agent);
    if !busy && !state.cloud.is_moving(agent) {
        return false;
    }
    // The switch showed a move when it was clicked; put it right.
    state.cloud.shared.publish_now();
    if busy {
        system(
            state,
            agent,
            "This agent is working; stop it or wait before moving it.",
        )
        .await;
    }
    true
}

/// Commit the user's preference only once the move actually succeeded.
/// Keep the registry lock across the row and live-set updates, as channel joins do.
/// A storage failure doesn't undo the physical move; report it on its console.
pub(super) fn moved(
    agents: &AgentHub,
    hub: &CloudHub,
    agent: AgentId,
    placement: Placement,
    note: String,
) -> String {
    let registry = lock(&agents.registry);
    if let Some(project) = registry.project_of(agent) {
        hub.set_project_default(&project.id, placement);
    }
    match remember_member(agents, agent, placement) {
        Ok(()) => note,
        Err(err) => format!("{note} Could not save the member's placement: {err}"),
    }
}

/// An explicit request for the current host still pins the member there.
/// No project default changes when no machine moves.
pub(in crate::event_loop) fn remember_destination(
    agents: &AgentHub,
    agent: AgentId,
    destination: PlacementView,
) -> Result<(), String> {
    let _registry = lock(&agents.registry);
    let placement = match destination {
        PlacementView::Cloud => Placement::Cloud,
        PlacementView::Local => Placement::Local,
    };
    remember_member(agents, agent, placement)
        .map_err(|err| format!("Could not save the member's placement: {err}"))
}

fn remember_member(agents: &AgentHub, agent: AgentId, placement: Placement) -> anyhow::Result<()> {
    use aura_store_db::{ChannelPlacement, MemberRole, WriteBatch};

    let Some(store) = &agents.channels else {
        return Ok(());
    };
    let Some(channel) = store.channel_of(&agent)? else {
        return Ok(());
    };
    let Some(mut member) = store
        .members(&channel)?
        .into_iter()
        .find(|row| row.agent_id == agent && row.role == MemberRole::Agent)
    else {
        return Ok(());
    };
    member.placement = Some(match placement {
        Placement::Cloud => ChannelPlacement::Cloud,
        Placement::Local => ChannelPlacement::Local,
    });
    let mut batch = WriteBatch::default();
    store.stage_member(&channel, &member, &mut batch)?;
    store.write(batch)?;
    match placement {
        Placement::Cloud => lock(&agents.cloud_members).insert(agent),
        Placement::Local => lock(&agents.cloud_members).remove(&agent),
    };
    Ok(())
}

/// Place `agent` on a cloud machine, showing the move on `console` and
/// holding its `mark` until the move ends.
async fn move_to_cloud(
    state: &mut LoopState<'_>,
    hub: Arc<CloudHub>,
    agent: AgentId,
    console: BootConsoleUi,
    mark: MoveMark,
) {
    let Some(request) = place_request(state, &hub, agent, false) else {
        console
            .end(
                false,
                "This agent has no project folder to run in the cloud.".to_string(),
            )
            .await;
        return;
    };
    place(state, hub, request, console, (mark, Start::Move));
}

/// Bring the reach of every placed channel member up to date
/// ([`crate::event_loop::inbox::refresh_reach`]), when the hub is up.
pub(in crate::event_loop) async fn refresh_reach(state: &LoopState<'_>) {
    if let Some(hub) = state.cloud.hub() {
        crate::event_loop::inbox::refresh_reach(&state.hub, &hub).await;
    }
}

/// Place the agent `request` asks for on a cloud machine, showing the
/// move on `console` and holding its `mark` until the move ends. Work
/// sent meanwhile waits in its queue; the loop starts it once it hears
/// the move ended, in the cloud or, when the move failed, here.
pub(super) fn place(
    state: &mut LoopState<'_>,
    hub: Arc<CloudHub>,
    request: PlaceRequest,
    console: BootConsoleUi,
    (mark, start): (MoveMark, Start),
) {
    let agent = request.agent;
    let shared = Arc::clone(&state.cloud.shared);
    // A member's start may be cancelled at any step ([`cancel_start`]).
    let cancel = (start == Start::Member).then(|| shared.starts.begin(agent));
    // The local kernel must not write for it from here on, and
    // its machine traces the conversation as a run of its own.
    state.idle.remove(&agent);
    state.hub.traces.close(agent);
    let ui = AgentUi::new(state.commands.clone(), agent);
    let agents = Arc::clone(&state.hub);
    let carry = (start == Start::Move).then(|| super::carry_work::CarryWork {
        agents: Arc::clone(&agents),
        accept_loss: shared
            .confirms
            .take(agent, move_anyway::Confirm::MoveUnsaved),
    });
    tokio::spawn(async move {
        if let Some(carry) = carry {
            if let Err(refusal) = carry.save(&shared, agent).await {
                console.end(false, refusal).await;
                drop(mark);
                return;
            }
        }
        let (boot, events) = BootReporter::channel();
        let shown = console.pump(events);
        let placing = Placing {
            hub: Arc::clone(&hub),
            ui,
            shared,
            start,
            cancel,
        };
        let (ok, note) = console
            .within(place_reported(placing, request, &boot))
            .await;
        drop(boot);
        let _ = shown.await;
        let note = if ok && start == Start::Move {
            moved(&agents, &hub, agent, Placement::Cloud, note)
        } else {
            note
        };
        console.end(ok, note).await;
        // After the console's last line, so queued work shows below it.
        drop(mark);
    });
}

/// What [`place_reported`] places with.
pub(super) struct Placing {
    pub(super) hub: Arc<CloudHub>,
    pub(super) ui: AgentUi,
    pub(super) shared: Arc<Shared>,
    pub(super) start: Start,
    /// Cancels a member's start, which then fails nothing
    pub(super) cancel: Option<CancellationToken>,
}

/// Place the agent `request` asks for, showing it on `boot`; whether it
/// went, and what to say. A member's failed start is kept for the loop
/// ([`super::member_start::settle_start`]) to fail or hold it by; a
/// cancelled one is not, whatever the placing came to.
pub(super) async fn place_reported(
    placing: Placing,
    request: PlaceRequest,
    boot: &BootReporter,
) -> (bool, String) {
    let Placing {
        hub,
        ui,
        shared,
        start,
        cancel,
    } = placing;
    let agent = request.agent;
    let (watched, snapshot) = watch_snapshot_stage(boot);
    let placed = start_within(START_TIMEOUT, snapshot, hub.place(request, &watched));
    let placed = until_cancelled(cancel.as_ref(), placed).await;
    drop(watched);
    let result = match placed {
        Some(result) if !cancel.as_ref().is_some_and(CancellationToken::is_cancelled) => result,
        _ => {
            info!(%agent, "placement cancelled");
            return (false, CANCELLED_NOTE.to_string());
        }
    };
    if result.is_ok() {
        let root = PathBuf::from(aura_engine_cloud::machine_env::WORKSPACE_DIR);
        ui.send(UiCommand::SetSandboxRemote(root)).await;
        // Last, after every script the placement ran, while the move
        // still holds its work: no reset comes after it.
        crate::event_loop::checkpoints::restore::restore_cloud(&hub, agent).await;
    }
    let (ok, note) = match result {
        Ok(view) => (true, format!(
            "Now running in the cloud on {} ({} vCPU). Its record syncs back here; `/local` brings it back.",
            view.machine.name, view.machine.vcpu
        )),
        Err(failure) => {
            let note = format!("Could not move the agent to the cloud: {}", failure.why);
            if start == Start::Member {
                shared.failed_starts.lock().insert(agent, failure);
            }
            (false, note)
        }
    };
    info!(%agent, %note, "placement");
    (ok, note)
}

/// What placing `agent` asks of `hub`. A channel member's start is
/// `clean` ([`PlaceRequest::clean`]): its machine starts from what is
/// shipped, not from what is open on this computer.
pub(super) fn place_request(
    state: &LoopState<'_>,
    hub: &CloudHub,
    agent: AgentId,
    clean: bool,
) -> Option<PlaceRequest> {
    let registry = lock(&state.hub.registry);
    let entry = registry.find(agent)?;
    let project = registry.project_of(agent)?;
    let folder = registry.project_folder(agent)?;
    let fork_from = entry
        .parent
        .as_deref()
        .map(zns_agent)
        .filter(|parent| hub.is_placed(*parent));
    Some(PlaceRequest {
        agent,
        agent_zns: entry.zns_id.clone(),
        name: entry.display_name().into_owned(),
        code: entry.code.clone(),
        project_id: project.id.clone(),
        project_dir: folder,
        build_command: None,
        fork_from,
        owner: state.auth.owner(),
        owner_name: state.auth.identity().display_name().map(str::to_string),
        clean,
    })
}

/// Archiving a cloud agent pulls its work and destroys its machine. One
/// whose start was cancelled is left to that start's letting go.
pub(in crate::event_loop) fn on_archive(state: &LoopState<'_>, agents: &[AgentId]) {
    let Some(hub) = state.cloud.hub() else {
        return;
    };
    let starts = &state.cloud.shared.starts;
    for agent in agents
        .iter()
        .copied()
        .filter(|agent| hub.is_placed(*agent) && !starts.holds(*agent))
    {
        let mark = MoveMark::take(&state.cloud.shared, agent);
        recall(state, &hub, agent, Recall::Archive, mark);
    }
}

<<<<<<< upstream
/// A HOST button or `/cloud pull|sleep|wake`.
pub(in crate::event_loop) async fn handle_host_action(
    state: &mut LoopState<'_>,
    agent_hex: &str,
    action: HostAction,
) {
    let agent = state.agent_or_active(agent_hex);
    if matches!(action, HostAction::MoveAnyway | HostAction::LocalAll) {
        super::local_fallback::handle(state, agent, action == HostAction::LocalAll).await;
        return;
    }
    if action == HostAction::StopRunner {
        stop_runner(state, agent);
        return;
    }
    let (Some(hub), Some(placed)) = (state.cloud.hub(), state.cloud.machine_of(agent)) else {
        system(
            state,
            agent,
            "This agent runs on this machine; `/cloud` moves it to a cloud machine.",
        )
        .await;
        return;
    };
    if let Some(refusal) = foreign_owner(state, &hub, placed) {
        system(state, agent, refusal).await;
        return;
    }
    if action == HostAction::Replace {
        // The agent's own machine: one it was spawned on isn't its to
        // replace, which the replace's checks say.
        super::user_replace::handle(state, &hub, agent).await;
        return;
    }
    if matches!(action, HostAction::MoveAnyway | HostAction::Destroy) {
        if turned_down(state, placed).await {
            return;
        }
        move_anyway::handle(state, hub, placed, action).await;
        return;
    }
    let ui = AgentUi::new(state.commands.clone(), agent);
    let agents = Arc::clone(&state.hub);
    let span = tracing::info_span!("host", %agent, ?action);
    tokio::spawn(async move {
        let noting = host_action_note(&hub, &agents, placed, action, &ui);
        let Some(note) = tracing::Instrument::instrument(noting, span).await else {
            return;
        };
        ui.send(UiCommand::ShowMessage(MessageData::new(
            MessageRole::System,
            note,
        )))
        .await;
    });
}

/// Stop the merge queue's cloud runners, saying how in `agent`'s chat.
fn stop_runner(state: &LoopState<'_>, agent: AgentId) {
    let ui = AgentUi::new(state.commands.clone(), agent);
    tokio::spawn(async move {
        let note = crate::event_loop::factory::runner::stop_all().await;
        ui.send(UiCommand::ShowMessage(MessageData::new(
            MessageRole::System,
            note,
        )))
        .await;
    });
}

/// Run `action` on `agent`'s machine, `agents` naming who in a wake's
/// records. Returns the note to show, or `None` when there is none (a
/// wake's console already says how it went).
async fn host_action_note(
    hub: &Arc<CloudHub>,
    agents: &Arc<AgentHub>,
    agent: AgentId,
    action: HostAction,
    ui: &AgentUi,
) -> Option<String> {
    let note = match action {
        HostAction::Pull => match hub.pull(agent).await {
            Ok(outcome) => format!("Cloud changes: {}.", outcome.describe()),
            Err(err) => format!("Could not pull the cloud changes: {err}"),
        },
        HostAction::Sleep => match hub.sleep(agent).await {
            Ok(()) => "The cloud machine is asleep; it wakes on the next message.".to_string(),
            Err(err) => format!("Could not put the machine to sleep: {err}"),
        },
        HostAction::Wake => {
            let console = BootConsoleUi::new(ui.clone(), BootKind::Wake)
                .about(agents)
                .cause("user");
            let (boot, events) = BootReporter::channel();
            let shown = console.pump(events);
            let result = console.within(hub.wake(agent, &boot)).await;
            drop(boot);
            let _ = shown.await;
            let (ok, note) = match result {
                Ok(()) => (true, "The cloud machine is awake.".to_string()),
                Err(err) => (false, format!("Could not wake the machine: {err}")),
            };
            if console.end(ok, note.clone()).await {
                return None;
            }
            note
        }
        HostAction::Flip
        | HostAction::LocalAll
        | HostAction::StopRunner
        | HostAction::MoveAnyway
        | HostAction::Destroy
        | HostAction::Replace => return None,
    };
    Some(note)
}

=======
>>>>>>> feature
/// `/cloud setup`: sign in to boxd and store a key in `AURA_HOME/.env`,
/// unless the Integrations panel holds one already.
pub(in crate::event_loop) async fn handle_setup(state: &mut LoopState<'_>) {
    let agent = state.active;
    // A key stored in the Integrations panel wins over `.env`; minting
    // another into `.env` would change nothing.
    if crate::integrations::get().is_some_and(|i| i.has_stored_boxd_key()) {
        let note = "boxd's key is stored in the Integrations panel and cloud mode uses it; \
                    nothing to set up. Disconnect boxd there to set up a new one.";
        system(state, agent, note.to_string()).await;
        return;
    }
    system(
        state,
        agent,
        format!(
            "Setting up cloud agents: this signs in to boxd in your browser and stores an API key in {}.",
            env_file().display()
        ),
    )
    .await;
    let ui = AgentUi::new(state.commands.clone(), agent);
    tokio::spawn(async move {
        let home = dirs::home_dir();
        let note = match crate::cloud::setup::run(home.as_deref(), &env_file()).await {
            Ok(key) => {
                format!("boxd key {key} saved. `/cloud` moves this agent to its own machine.")
            }
            Err(err) => format!("Cloud setup did not finish: {err}"),
        };
        ui.send(UiCommand::ShowMessage(MessageData::new(
            MessageRole::System,
            note,
        )))
        .await;
    });
}

/// Say why a move or a return can't go ahead: on its console, if shown.
async fn refuse(
    state: &LoopState<'_>,
    console: Option<&BootConsoleUi>,
    agent: AgentId,
    note: String,
) {
    match console {
        Some(console) => {
            console.end(false, note).await;
        }
        None => system(state, agent, note).await,
    }
}

fn env_file() -> PathBuf {
    aura_config::AuraHome::resolve()
        .map_or_else(|_| PathBuf::from("aura_data"), |home| home.path)
        .join(".env")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::event_loop::{channels, subagents::tests::fixture};
    use aura_engine_cloud::{snapshots::AuraBinary, FakeProvider};
    use aura_store_db::{ChannelPlacement, NewChannel};

    #[tokio::test]
    async fn explicit_member_moves_change_live_and_reloaded_placement_both_ways() {
        let fixture = fixture("unused");
        let agents = &fixture.hub;
        let channel = channels::create_channel(
            agents,
            NewChannel {
                slug: "site".into(),
                title: "Site".into(),
                ..NewChannel::default()
            },
        )
        .await
        .unwrap();
        let member = channels::add_agent(agents, channel.coordinator, "reviewer")
            .unwrap()
            .agent_id();
        let dir = tempfile::tempdir().unwrap();
        let hub = CloudHub::new(
            aura_config::CloudConfig::defaults(),
            fixture.records.clone(),
            dir.path().join("cloud"),
            Arc::new(FakeProvider::new()),
            AuraBinary::Installed,
        )
        .unwrap();
        let store = agents.channels.as_ref().unwrap();
        for (placement, expected) in [
            (Placement::Cloud, ChannelPlacement::Cloud),
            (Placement::Local, ChannelPlacement::Local),
        ] {
            assert_eq!(
                moved(agents, &hub, member, placement, "done".into()),
                "done"
            );
            let cloud = placement == Placement::Cloud;
            assert_eq!(lock(&agents.cloud_members).contains(&member), cloud);
            let row = store
                .members(&channel.id)
                .unwrap()
                .into_iter()
                .find(|row| row.agent_id == member)
                .unwrap();
            assert_eq!(row.placement, Some(expected));
            let reloaded = channels::load_channels(Some(store), &mut lock(&agents.registry));
            assert_eq!(reloaded.cloud.contains(&member), cloud);
        }
    }
}
