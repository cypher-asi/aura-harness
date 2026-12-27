//! User-directed handback works even while cloud reconnection is pending.
use super::move_anyway::Confirm;
use super::*;

pub(super) async fn handle(state: &mut LoopState<'_>, agent: AgentId, all: bool) {
    if let Some(reason) = crate::event_loop::cloud_mode::refused_here(&state.hub) {
        system(state, agent, reason).await;
        return;
    }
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
        // A forced handback can interrupt a prompt already taken by the
        // remote. Resume its checkpoint instead of replaying the request.
        state.cloud.shared.turn_prompts.lock().remove(&member);
        make_local(state, member).await;
    }
    Ok(())
}

/// Resolve lost placements. A desktop can use its local copy. A cloud
/// hub keeps the work parked until a new start is explicitly authorized.
/// Keep refused prompts until their own completion reaches the loop.
pub(super) async fn brought_home(state: &mut LoopState<'_>, hub: &CloudHub) {
    let homes = hub.take_brought_home();
    if homes.is_empty() {
        return;
    }
    for home in homes {
        let members: Vec<AgentId> = std::iter::once(home.agent)
            .chain(home.children)
            .filter(|member| lock(&state.hub.registry).find(*member).is_some())
            .collect();
        if members.is_empty() {
            info!(agent = %home.agent, why = %home.why, "Let go of a placement no agent here has");
            continue;
        }
        if state.hub.is_cloud_hub() {
            for member in members {
                park_remote(state, member, &home.why).await;
            }
            continue;
        }
        info!(agent = %home.agent, why = %home.why, "A cloud agent runs here again");
        let agents = Arc::clone(&state.hub);
        let preparing = members.clone();
        let prepared = tokio::task::spawn_blocking(move || {
            for member in preparing {
                crate::event_loop::channels::local::prepare(&agents, member)?;
            }
            Ok::<_, anyhow::Error>(())
        })
        .await;
        if let Err(error) = prepared.map_err(anyhow::Error::from).and_then(|done| done) {
            warn!(agent = %home.agent, %error, "Could not record a brought-home agent as local");
        }
        for member in members {
            make_local(state, member).await;
        }
        system(state, home.agent, home_note(&home.why)).await;
    }
    state.cloud.shared.publish_now();
}

/// What an agent's chat says when it came home at start, for `why`.
fn home_note(why: &str) -> String {
    format!(
        "Runs on this computer again: {}. It continues from its last local record and work \
         checkpoint; newer unsynced work on the old machine isn't carried over. `/cloud` places \
         it again.",
        why.trim().trim_end_matches('.')
    )
}

fn forget_machine(state: &mut LoopState<'_>, member: AgentId) {
    state.cloud.shared.saved.lock().remove(&member);
    state.cloud.shared.stale.lock().insert(member);
    state.cloud.shared.plans.lock().remove(&member);
    lock(&state.hub.cloud_starts).remove(&member);
    state.idle.remove(&member);
    state.hub.status.set_starting(member, false);
    if state.cloud.cancel(member) {
        state.cloud.shared.fallback_turns.lock().insert(member);
    }
}

async fn park_remote(state: &mut LoopState<'_>, member: AgentId, why: &str) {
    forget_machine(state, member);
    lock(&state.hub.cloud_members).insert(member);
    if !state.hub.inbox.is_stopped(member) {
        let retry = crate::event_loop::recover::hold_for_manual_start(state, member, why);
        let note = format!("Cloud machine unavailable: {why}. {retry}");
        state.hub.status.fail(member, &note);
        system(state, member, note).await;
    }
}

async fn make_local(state: &mut LoopState<'_>, member: AgentId) {
    forget_machine(state, member);
    lock(&state.hub.cloud_members).remove(&member);
    let held = state.hub.recovery.is_held(member);
    crate::event_loop::recover::release(state, member);
    state.hub.recovery.started(member);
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
