//! User-directed handback works even while cloud reconnection is pending.
use super::move_anyway::Confirm;
use super::*;

pub(super) async fn handle(state: &mut LoopState<'_>, agent: AgentId, all: bool) {
    let hub = match state.cloud.available_hub() {
        Some(hub) => hub,
        None => match super::connection::prepare_hub(state, &BootReporter::none()).await {
            Ok(hub) => hub,
            Err(why) => {
                system(state, agent, why).await;
                return;
            }
        },
    };
    let root = hub.machine_root(agent).unwrap_or(agent);
    let what = if all {
        Confirm::LocalAll
    } else {
        Confirm::MoveAnyway
    };
    if !state.cloud.shared.confirms.take(root, what) {
        warn(state, agent, root, what, all).await;
        return;
    }
    let targets = targets(state, &hub, root, all);
    let mut notes = Vec::new();
    for target in targets {
        if let Some(refusal) = foreign_owner(state, &hub, target) {
            notes.push(refusal);
            continue;
        }
        match move_one(state, &hub, target, all).await {
            Ok(()) => notes.push(format!("{} now runs locally.", &target.to_hex()[..8])),
            Err(why) => notes.push(format!("{}: {why}", &target.to_hex()[..8])),
        }
    }
    if all {
        notes.push(crate::event_loop::factory::runner::stop_all().await);
    }
    state.cloud.finish_local_connection();
    state.cloud.shared.publish_now();
    super::placement::refresh_reach(state).await;
    system(state, agent, notes.join("\n")).await;
}

fn targets(state: &LoopState<'_>, hub: &CloudHub, root: AgentId, all: bool) -> HashSet<AgentId> {
    if !all {
        return HashSet::from([root]);
    }
    hub.placed()
        .iter()
        .filter_map(|(hex, _)| AgentId::from_hex(hex).ok())
        .chain(lock(&state.hub.cloud_members).iter().copied())
        .map(|agent| hub.machine_root(agent).unwrap_or(agent))
        .collect()
}

async fn move_one(
    state: &mut LoopState<'_>,
    hub: &CloudHub,
    agent: AgentId,
    all: bool,
) -> Result<(), String> {
    if state.cloud.is_moving(agent) || state.hub.is_running(agent) {
        return Err("finish or cancel its current move or local turn first".to_string());
    }
    let mut members = vec![agent];
    members.extend(
        hub.machine_spawns()
            .iter()
            .filter_map(|(root, child)| (*root == agent).then_some(*child)),
    );
    let agents = Arc::clone(&state.hub);
    let preparing = members.clone();
    tokio::task::spawn_blocking(move || {
        for member in preparing {
            crate::event_loop::channels::local::prepare(&agents, member)?;
            if all {
                crate::event_loop::channels::local::default_here(&agents, member)?;
            }
        }
        Ok::<_, anyhow::Error>(())
    })
    .await
    .map_err(|e| e.to_string())?
    .map_err(|e| e.to_string())?;
    hub.use_local_copy(agent).await.map_err(|e| e.to_string())?;
    if let Some(project) = lock(&state.hub.registry).project_of(agent) {
        hub.set_project_default(&project.id, Placement::Local);
    }
    for member in members {
        make_local(state, member).await;
    }
    Ok(())
}

async fn make_local(state: &mut LoopState<'_>, member: AgentId) {
    state.cloud.shared.saved.lock().remove(&member);
    state.cloud.shared.stale.lock().insert(member);
    state.cloud.shared.plans.lock().remove(&member);
    lock(&state.hub.cloud_members).remove(&member);
    lock(&state.hub.cloud_starts).remove(&member);
    state.idle.remove(&member);
    let held = state.hub.recovery.is_held(member);
    crate::event_loop::recover::release(state, member);
    state.hub.recovery.started(member);
    state.hub.status.set_starting(member, false);
    if state.cloud.is_running(member) {
        state.cloud.shared.fallback_turns.lock().insert(member);
        state.cloud.cancel(member);
    }
    let folder = lock(&state.hub.registry).project_folder(member);
    if let Some(folder) = folder {
        AgentUi::new(state.commands.clone(), member)
            .send(UiCommand::SetSandboxRoot(folder))
            .await;
    }
    // Startup owns interrupted turns; otherwise existing queued work can go now.
    if !state.cloud.is_running(member) {
        if held && state.queued.len(member) == 0 {
            let prompt = crate::event_loop::inbox::resume_prompt_for(state, member, true);
            crate::event_loop::delivery::deliver(
                state,
                member,
                crate::event_loop::steering::SteerSource::Harness,
                prompt,
                false,
            )
            .await;
        } else {
            crate::event_loop::start_next(state, member).await;
        }
    }
}

async fn warn(state: &LoopState<'_>, agent: AgentId, root: AgentId, what: Confirm, all: bool) {
    state.cloud.shared.confirms.warned(root, what);
    let command = if all { "/local all" } else { "/local force" };
    let scope = if all {
        "All your cloud agents and merge queues"
    } else {
        "This machine's agents"
    };
    system(
        state,
        agent,
        format!(
            "{scope} will continue here from the last saved local records and work checkpoints. \
         Newer unsynced work stays on the cloud machines. They will be retained for recovery, \
         may still be running and billing, and will not be reattached automatically. \
         Run `{command}` again to confirm."
        ),
    )
    .await;
}
