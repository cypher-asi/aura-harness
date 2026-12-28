use super::hub_switch;
use super::recall_home::{recall, Recall};
use super::*;
use crate::hub_switch::HubSwitch;
use aura_engine_cloud::hub::StartClaim;

mod eligibility;
mod pending;
pub(super) use eligibility::live_channel;
pub(super) use pending::PendingMove;

/// The footer switch, `/cloud` and `/local`.
pub(in crate::event_loop) async fn handle_set_placement(
    state: &mut LoopState<'_>,
    agent_hex: &str,
    placement: PlacementView,
) {
    let agent = if agent_hex.is_empty() {
        state.active
    } else if let Ok(agent) = AgentId::from_hex(agent_hex) {
        agent
    } else {
        state.cloud.shared.publish_now();
        return;
    };
    if placement == PlacementView::Local && state.hub.is_cloud_hub() {
        // The switch showed a move when it was clicked; put it right.
        state.cloud.shared.publish_now();
        system(state, agent, crate::hub_mode::RUNS_NO_AGENTS).await;
        return;
    }
    if placement == PlacementView::Local && state.cloud.connecting() {
        super::local_fallback::handle(state, agent, false).await;
        return;
    }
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
        } else {
            hub_switch::to_local(state, agent);
        }
        return;
    }
    let activation = if placement == PlacementView::Cloud && hub_switch::applies(state, agent) {
        match hub_switch::switch_for(state) {
            Ok(switch) => switch,
            Err(why) => {
                state.cloud.shared.publish_now();
                system(state, agent, why).await;
                return;
            }
        }
    } else {
        None
    };
    move_agent(state, agent, placement, activation).await;
}

/// A repeat move resumes the saved machine before activating a coordinator's hub.
async fn move_agent(
    state: &mut LoopState<'_>,
    agent: AgentId,
    placement: PlacementView,
    activation: Option<HubSwitch>,
) {
    // A move shows from the moment it's asked for, connecting included.
    let mark = MoveMark::take(&state.cloud.shared, agent);
    let console = (placement == PlacementView::Cloud).then(|| {
        let kind = if state.cloud.is_cloud(agent) {
            BootKind::CloudHub
        } else {
            BootKind::Move
        };
        BootConsoleUi::new(AgentUi::new(state.commands.clone(), agent), kind)
            .about(&state.hub)
            .cause("user")
    });
    if state.cloud.hub().is_none() {
        if let Some(console) = console {
            PendingMove::queue(state, agent, console, mark, activation).await;
            return;
        }
    }
    let hub = match connect(state, agent, console.as_ref()).await {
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
    if let Some(console) = console {
        move_to_cloud(state, hub, agent, console, mark, activation).await;
    } else if hub.is_placed(agent) {
        recall(state, &hub, agent, Recall::Move, mark);
    } else if let Err(note) = remember_destination(&state.hub, agent, placement) {
        system(state, agent, note).await;
    } else {
        hub_switch::to_local(state, agent);
    }
}

async fn move_to_cloud(
    state: &mut LoopState<'_>,
    hub: Arc<CloudHub>,
    agent: AgentId,
    console: BootConsoleUi,
    mark: MoveMark,
    activation: Option<HubSwitch>,
) {
    if let Err(why) = eligibility::prepare(state, &hub, agent).await {
        console.end(false, why).await;
        return;
    }
    if hub.is_placed(agent) {
        let agents = Arc::clone(&state.hub);
        tokio::spawn(async move {
            if !eligibility::reconnect(&hub, &console, agent).await {
                return;
            }
            let mut note = "This agent already runs in the cloud.".to_string();
            if let Err(why) = remember_destination(&agents, agent, PlacementView::Cloud) {
                note.push_str(&format!(" {why}"));
            }
            hub_switch::finish(activation, &console, note, mark, &agents).await;
        });
        return;
    }
    let Some(request) = place_request(state, &hub, agent, false) else {
        console
            .end(
                false,
                "This agent has no project folder to run in the cloud.".into(),
            )
            .await;
        return;
    };
    place(
        state,
        hub,
        request,
        console,
        (mark, Start::Move, activation),
    );
}

/// Turn down a move of `agent` while it works or is already moving.
/// Returns whether it was turned down.
pub(super) async fn turned_down(state: &LoopState<'_>, agent: AgentId) -> bool {
    let busy = state.hub.is_running(agent) || state.cloud.is_running(agent);
    if !busy
        && !state.cloud.is_moving(agent)
        && !state.cloud.shared.checking_hub.lock().contains(&agent)
    {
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

/// Bring the reach of every placed channel member up to date
/// ([`crate::event_loop::inbox::refresh_reach`]), when the hub is up.
pub(in crate::event_loop) async fn refresh_reach(state: &LoopState<'_>) {
    if let Some(hub) = state.cloud.hub() {
        crate::event_loop::inbox::refresh_reach(&state.hub, &hub).await;
    }
}

/// Place the agent `request` asks for on a cloud machine, showing the
/// move and any hub activation on the same `console`.
/// Work sent during placement waits in its queue. The loop
/// starts it once it hears the move ended, in the cloud or, when the
/// move failed, here.
pub(super) fn place(
    state: &mut LoopState<'_>,
    hub: Arc<CloudHub>,
    request: PlaceRequest,
    console: BootConsoleUi,
    (mark, start, activation): (MoveMark, Start, Option<HubSwitch>),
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
        let placing = Placing {
            hub: Arc::clone(&hub),
            ui,
            shared,
            start,
            cancel,
        };
        let (ok, note) = console
            .report(async |boot| {
                if let Some(carry) = carry {
                    let save = carry.save(&placing.shared, agent);
                    let stage = BootStage::SaveWork;
                    let saving =
                        boot.wait(stage, "Checking for changes to carry to the VM", None, save);
                    if let Err(refusal) = boot.run(stage, saving).await {
                        return (false, refusal);
                    }
                }
                place_reported(placing, request, &boot).await
            })
            .await;
        let note = if ok && start == Start::Move {
            moved(&agents, &hub, agent, Placement::Cloud, note)
        } else {
            note
        };
        if ok {
            hub_switch::finish(activation, &console, note, mark, &agents).await;
        } else {
            console.end(false, note).await;
        }
    });
}

/// What [`place_reported`] places with.
pub(super) struct Placing {
    pub(super) hub: Arc<CloudHub>,
    pub(super) ui: AgentUi,
    pub(super) shared: Arc<Shared>,
    pub(super) start: Start,
    /// Cancels a member's start, which then fails nothing
    pub(super) cancel: Option<(CancellationToken, StartClaim)>,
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
    let (watched, snapshot) = boot.watch_stage(BootStage::Snapshot);
    let (cancel, claim) = cancel.unzip();
    let claim = claim.unwrap_or_default();
    let placed = start_within(
        START_TIMEOUT,
        snapshot,
        hub.place_start(request, &watched, &claim),
    );
    let placed = until_cancelled(cancel.as_ref(), placed).await;
    drop(watched);
    let result = match placed {
        Some(result) if !cancel.as_ref().is_some_and(CancellationToken::is_cancelled) => result,
        _ => {
            info!(%agent, "placement cancelled");
            return (false, CANCELLED_NOTE.to_string());
        }
    };
    let (ok, note) = match result {
        Ok(view) => {
            let mut note = format!(
                "Now running in the cloud on {} ({} vCPU). Its record syncs back here; `/local` brings it back.",
                view.machine.name, view.machine.vcpu
            );
            super::carry_work::restore(&hub, &ui, agent, boot, &mut note).await;
            (true, note)
        }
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

/// Channel members start from published work ([`PlaceRequest::clean`]).
pub(super) fn place_request(
    state: &LoopState<'_>,
    hub: &CloudHub,
    agent: AgentId,
    clean: bool,
) -> Option<PlaceRequest> {
    let owner = owners::current(state);
    // Model inheritance can lock the registry itself.
    let model = submit::model::placement(state, hub, agent, &owner);
    let registry = lock(&state.hub.registry);
    let entry = registry.find(agent)?;
    let project = registry.project_of(agent)?;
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
        project_dir: registry.project_folder(agent)?,
        build_command: None,
        fork_from,
        model,
        owner,
        owner_name: state.auth.identity().display_name().map(str::to_string),
        clean,
    })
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
