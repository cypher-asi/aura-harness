use super::*;

/// How the user who placed `agent` is named here.
fn owner_label(hub: &CloudHub, agent: AgentId) -> String {
    owner_text(hub.owner_of(agent).as_ref(), hub.owner_name_of(agent))
}

/// How `owner`, saved as `name`, is named here.
fn owner_text(owner: Option<&aura_core_auth::Owner>, name: Option<String>) -> String {
    name.unwrap_or_else(|| match owner {
        Some(aura_core_auth::Owner::Zid { .. }) => "another user".to_string(),
        _ => "local profile".to_string(),
    })
}

/// The owner's name when `agent` was placed by someone other than
/// `current`.
fn foreign_label(
    cloud: Option<&Arc<CloudHub>>,
    agent: AgentId,
    current: &aura_core_auth::Owner,
) -> Option<String> {
    let hub = cloud?;
    let owner = hub.owner_of(agent)?;
    (!current.manages(&owner)).then(|| owner_label(hub, agent))
}

/// The agent placed on the machine `agent` runs on: the one that spawned
/// it there, or `agent` itself.
fn placed_for(cloud: Option<&Arc<CloudHub>>, agent: AgentId) -> AgentId {
    cloud
        .and_then(|hub| hub.machine_root(agent))
        .unwrap_or(agent)
}

pub(super) fn placement_state(
    cloud: Option<&Arc<CloudHub>>,
    shared: &Shared,
    agent: AgentId,
    current: &aura_core_auth::Owner,
) -> PlacementState {
    if cloud.is_none() {
        if let Some(saved) = shared.saved.lock().get(&agent).cloned() {
            return saved_state(&saved, agent, shared, current);
        }
    }
    let spawned = agent;
    let agent = placed_for(cloud, agent);
    let moving = shared.moving.lock().contains(&agent);
    let placement = match cloud.map_or(Placement::Local, |hub| hub.placement_of(agent)) {
        Placement::Local => PlacementView::Local,
        Placement::Cloud => PlacementView::Cloud,
    };
    let machine = cloud.and_then(|hub| hub.fleet().view(&agent.to_hex()));
    let in_cloud = placement == PlacementView::Cloud;
    let asleep = in_cloud && machine.as_ref().is_some_and(|view| !view.state.is_awake());
    // A machine's cost is counted once, on the agent placed on it.
    let machine_cost = (cloud.filter(|_| in_cloud && agent == spawned))
        .and_then(|hub| hub.cost(agent))
        .map(|cost| host_info::machine_cost_view(&cost, asleep));
    PlacementState {
        placement,
        moving: if shared.checking_hub.lock().contains(&agent) {
            Some("checking cloud hub".into())
        } else {
            moving.then(|| placement.moving_label().to_string())
        },
        asleep,
        machine: machine
            .as_ref()
            .map(|view| view.machine.name.clone())
            .filter(|name| in_cloud && !name.is_empty()),
        machine_state: machine.map(|view| view.state.label().to_string()),
        cloud_ready: cloud.is_some() || matches!(current, aura_core_auth::Owner::Zid { .. }),
        owner: foreign_label(cloud, agent, current),
        runs_on: (agent != spawned).then(|| agent.to_hex()),
        machine_cost,
    }
}

/// Where an agent the hub's saved placements name runs, while the hub
/// is down: in the cloud, as the hub would say once it is up, on the
/// machine of `saved.root` when that is another agent than `agent`.
/// Nothing is known of its machine meanwhile.
fn saved_state(
    saved: &aura_engine_cloud::hub::SavedPlacement,
    agent: AgentId,
    shared: &Shared,
    current: &aura_core_auth::Owner,
) -> PlacementState {
    let placement = PlacementView::Cloud;
    let moving = shared.moving.lock().contains(&saved.root);
    PlacementState {
        placement,
        moving: moving.then(|| placement.moving_label().to_string()),
        asleep: false,
        machine_state: None,
        cloud_ready: matches!(current, aura_core_auth::Owner::Zid { .. }),
        owner: (!current.manages(&saved.owner))
            .then(|| owner_text(Some(&saved.owner), saved.owner_name.clone())),
        machine: None,
        runs_on: (saved.root != agent).then(|| saved.root.to_hex()),
        machine_cost: None,
    }
}

pub(super) async fn build_view(
    hub: &Arc<AgentHub>,
    cloud: Option<&Arc<CloudHub>>,
    shared: &Shared,
    agent: AgentId,
    current: &aura_core_auth::Owner,
    sampler: &mut Option<aura_engine_cloud::host::HostSampler>,
) -> Option<HostView> {
    let (project_agents, folder) = project_agents(hub, agent);
    let placed = placed_for(cloud, agent);
    let mut view = match cloud.and_then(|c| c.fleet().view(&placed.to_hex()).map(|v| (c, v))) {
        Some((cloud, machine)) => HostView {
            agent_id: agent.to_hex(),
            ..cloud_agent_view(cloud, placed, &machine)
        },
        None => local_agent_view(cloud, agent, folder, sampler, current).await?,
    };
    add_links(hub, cloud, &mut view, (agent, placed));
    let (rows, costs) = project_rows(hub, cloud, shared, current, &project_agents);
    view.project = rows;
    view.project_total = host_info::project_total_by_owner(&costs);
    // A runner is stopped from its merge-runner instance in AGENTS (or
    // `/cloud stop-runner`); HOST lists its machine and costs.
    view.runners = crate::event_loop::factory::runner::rows();
    if hub.is_cloud_hub() {
        if view.placement == PlacementView::Cloud {
            view.actions.retain(|action| *action != HostAction::Flip);
        }
        return Some(view);
    }
    let saved = shared.saved.lock().contains_key(&agent);
    if (saved || cloud.is_some_and(|hub| hub.is_placed(placed)))
        && !view.actions.contains(&HostAction::MoveAnyway)
    {
        view.actions.push(HostAction::MoveAnyway);
    }
    if saved || cloud.is_some_and(|hub| !hub.placed().is_empty()) || !view.runners.is_empty() {
        view.actions.push(HostAction::LocalAll);
    }
    if !view.runners.is_empty() {
        view.actions.push(HostAction::StopRunner);
    }
    Some(view)
}

/// Give `view` the live preview links of `agent`'s host: this computer's,
/// or those of the machine `placed` runs on, which sleeps without them.
fn add_links(
    hub: &AgentHub,
    cloud: Option<&Arc<CloudHub>>,
    view: &mut HostView,
    (agent, placed): (AgentId, AgentId),
) {
    let links = match (view.placement, cloud) {
        (aura_ui::host::PlacementView::Local, _) => hub.factory.previews.links(),
        (aura_ui::host::PlacementView::Cloud, Some(cloud)) => {
            let hex = placed.to_hex();
            let asleep = cloud
                .fleet()
                .view(&hex)
                .is_some_and(|v| v.state.is_asleep());
            if asleep {
                view.links_note = Some("links return when the machine wakes".to_string());
                return;
            }
            cloud.previews_of(&hex)
        }
        (aura_ui::host::PlacementView::Cloud, None) => return,
    };
    view.links = link_rows(hub, &links, agent);
}

/// The HOST rows of `links`, seen from `agent`.
fn link_rows(
    hub: &AgentHub,
    links: &[aura_core_types::preview::PreviewLink],
    agent: AgentId,
) -> Vec<aura_ui::host::HostLink> {
    if links.is_empty() {
        return Vec::new();
    }
    let registry = lock(&hub.registry);
    host_info::link_rows(links, agent, |hex| {
        let id = AgentId::from_hex(hex).ok()?;
        registry.find(id).map(|a| a.display_name().into_owned())
    })
}

/// The live agents of `agent`'s project, with their names, and its folder.
fn project_agents(hub: &AgentHub, agent: AgentId) -> (Vec<(AgentId, String)>, Option<PathBuf>) {
    let registry = lock(&hub.registry);
    let project = registry.project_of(agent).map(|p| p.id.clone());
    let folder = registry.project_folder(agent);
    let agents: Vec<(AgentId, String)> = registry
        .agents()
        .iter()
        .filter(|a| !a.archived && !a.removed && a.project_id == project)
        .map(|a| (a.agent_id(), a.display_name().into_owned()))
        .collect();
    (agents, folder)
}

fn cloud_agent_view(
    cloud: &CloudHub,
    agent: AgentId,
    machine: &aura_engine_cloud::fleet::MachineView,
) -> HostView {
    let mut view = host_info::cloud_view(
        agent,
        machine,
        cloud.host_stats(agent).as_ref(),
        cloud.cost(agent).as_ref(),
        &cloud.ledger_rows(agent, 20),
    );
    let owner = cloud
        .owner_of(agent)
        .unwrap_or(aura_core_auth::Owner::Local);
    let now = u64::try_from(chrono::Utc::now().timestamp_millis()).unwrap_or(0);
    host_info::add_owner_and_models(
        &mut view,
        &owner_label(cloud, agent),
        &cloud.plan_status(&owner),
        now,
    );
    if let Some(sync) = cloud.sync_status(agent) {
        host_info::add_sync(&mut view, &sync, now);
    }
    if let Some(placed) = cloud.placed_agent(agent) {
        if let Some(branch) = placed.branch.as_deref() {
            let token = placed
                .repo
                .as_ref()
                .and_then(|repo| cloud.repo_status(repo));
            host_info::add_git(
                &mut view,
                &host_info::GitFacts {
                    branch,
                    repo: placed.repo.as_ref(),
                    token: token.as_ref(),
                    fetched: placed.fetched_tip.as_deref(),
                },
                now,
            );
        }
    }
    view
}

/// This machine's view, sampled off the runtime with `sampler` (made on
/// first use, over the project `folder`'s disk).
async fn local_agent_view(
    cloud: Option<&Arc<CloudHub>>,
    agent: AgentId,
    folder: Option<PathBuf>,
    sampler: &mut Option<aura_engine_cloud::host::HostSampler>,
    current: &aura_core_auth::Owner,
) -> Option<HostView> {
    let disk = folder.unwrap_or_else(|| PathBuf::from("."));
    let mut taken = sampler
        .take()
        .unwrap_or_else(|| aura_engine_cloud::host::HostSampler::new(disk, None));
    let (back, stats) = tokio::task::spawn_blocking(move || {
        let stats = taken.sample();
        (taken, stats)
    })
    .await
    .ok()?;
    *sampler = Some(back);
    let ready = cloud.is_some() || matches!(current, aura_core_auth::Owner::Zid { .. });
    let key_file = aura_config::env_file::report()
        .and_then(|r| r.loaded_files().last().map(|p| p.display().to_string()));
    Some(host_info::local_view(
        agent,
        &stats,
        ready,
        key_file.as_deref(),
    ))
}

/// The project rows, and each cloud agent's cost by its owner's label.
fn project_rows(
    hub: &AgentHub,
    cloud: Option<&Arc<CloudHub>>,
    shared: &Shared,
    current: &aura_core_auth::Owner,
    project_agents: &[(AgentId, String)],
) -> (
    Vec<HostRow>,
    Vec<(String, aura_engine_cloud::cost::CostEstimate)>,
) {
    let mut costs = Vec::new();
    let rows = project_agents
        .iter()
        .map(|(id, name)| {
            let placed = placed_for(cloud, *id);
            match cloud.and_then(|c| c.fleet().view(&placed.to_hex()).map(|v| (c, v))) {
                Some((cloud, machine)) => {
                    // A machine's cost is counted once, on the agent placed on it.
                    let cost = (placed == *id).then(|| cloud.cost(*id)).flatten();
                    if let Some(cost) = &cost {
                        costs.push((owner_label(cloud, *id), cost.clone()));
                    }
                    host_info::cloud_row(
                        *id,
                        name,
                        &machine,
                        cost.as_ref(),
                        foreign_label(Some(cloud), placed, current),
                    )
                }
                None => host_info::local_row(
                    *id,
                    name,
                    hub.is_running(*id) || shared.running.lock().contains_key(id),
                ),
            }
        })
        .collect::<Vec<HostRow>>();
    (rows, costs)
}
