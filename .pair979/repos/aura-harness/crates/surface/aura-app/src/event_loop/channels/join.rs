use super::*;

/// Make `child`, just registered under `parent`, a member of the channel
/// `parent` is in, if any: an agent of it when `parent` coordinates the
/// channel, else a subagent. Returns the channel's id.
///
/// The child's agent row and its member row land in one batch, so a
/// member never lacks its agent row. A child without a folder of its own
/// gets the one it works in now ([`AgentRegistry::project_folder`]) in
/// that row, so it keeps working there when the channel's project, and
/// so its coordinator, moves. The registry lock is held from reading the
/// channel to updating [`AgentHub::hidden_members`], so a join and a
/// project change ([`update_channel`]) never interleave: the child is
/// hidden or listed as the channel's project is when it joins, and the
/// row written is the registry's current one with no registry save
/// landing between. Like the registry's own saves, the reads and the
/// write are synchronous: a few point reads and one small batch.
///
/// # Errors
/// Returns an error if the channel store cannot be read or written, or
/// `child` is not in the registry. Callers log it: a failed join must
/// not fail the spawn.
pub(crate) fn join_parent_channel(
    hub: &AgentHub,
    parent: AgentId,
    child: &RegisteredAgent,
) -> anyhow::Result<Option<String>> {
    let Some(store) = hub.channels.as_ref() else {
        return Ok(None);
    };
    let child_id = child.agent_id();
    let mut registry = lock(&hub.registry);
    let Some((channel_id, channel)) = parent_channel(store, parent)? else {
        return Ok(None);
    };
    let role = if channel.coordinator == parent || is_lead_agent(&registry, parent) {
        MemberRole::Agent
    } else {
        MemberRole::Subagent
    };
    let member = MemberRecord {
        agent_id: child_id,
        role,
        parent: Some(parent),
        joined_at: chrono::Utc::now(),
        placement: None,
    };
    // An agent of a local channel gets a worktree of its own; a subagent
    // works in its member's.
    let own = (role == MemberRole::Agent && channel.placement != ChannelPlacement::Cloud)
        .then(|| own_folder(&registry, child_id))
        .flatten();
    write_member(store, &mut registry, &channel_id, &member, own)?;
    registry.mark_channel_members([child_id]);
    lock(&hub.channel_members).insert(child_id);
    if !has_known_project(&registry, &channel) {
        lock(&hub.hidden_members).insert(child_id);
    }
    drop(registry);
    info!(
        channel_id = %channel_id,
        agent = %child_id.to_hex(),
        parent = %parent.to_hex(),
        ?role,
        "Agent joined its parent's channel"
    );
    Ok(Some(channel_id))
}

/// The id and record of the channel `parent` is in, if any.
fn parent_channel(
    store: &ChannelStore,
    parent: AgentId,
) -> anyhow::Result<Option<(String, ChannelRecord)>> {
    let Some(channel_id) = store
        .channel_of(&parent)
        .with_context(|| format!("reading the channel of {}", parent.to_hex()))?
    else {
        return Ok(None);
    };
    let channel = store
        .get(&channel_id)
        .with_context(|| format!("reading channel {channel_id}"))?
        .with_context(|| format!("channel {channel_id} of {} is missing", parent.to_hex()))?;
    Ok(Some((channel_id, channel)))
}

/// Have `draft`, a new member of a local channel and an instance of
/// `definition`, work in a worktree of its own when its folder is in a
/// repository.
///
/// # Errors
/// The worktree can't be made: the member is not added rather than
/// quietly sharing the user's checkout.
fn give_own_folder(
    registry: &AgentRegistry,
    draft: &mut RegisteredAgent,
    definition: &str,
) -> anyhow::Result<()> {
    let own = crate::isolation::member::member_folder(
        registry.data_dir(),
        draft.folder.as_deref(),
        Some(definition),
        &draft.agent_id().to_hex(),
    )
    .map_err(|err| anyhow::anyhow!("could not give the new member a worktree of its own: {err}"))?;
    if own.is_some() {
        draft.folder = own;
    }
    Ok(())
}

/// The worktree folder of its own new local member `agent` works in,
/// made from the folder it would share ([`crate::isolation::member`]).
/// `None` when that folder is in no repository, or the worktree can't be
/// made (logged): the member shares the folder then, and the git tools'
/// checkout guard keeps its commits out of it.
fn own_folder(registry: &AgentRegistry, agent: AgentId) -> Option<std::path::PathBuf> {
    let found = registry.find(agent)?;
    crate::isolation::member::member_folder(
        registry.data_dir(),
        registry.project_folder(agent).as_deref(),
        found.definition.as_deref(),
        &agent.to_hex(),
    )
    .inspect_err(|err| {
        warn!(agent = %agent.to_hex(), error = %err, "Could not give a channel member its own worktree; it shares the project folder and can't commit there");
    })
    .ok()
    .flatten()
}

/// Write the agent row of `member` and its member row of `channel_id` in
/// one batch, the member working in `own` when given.
pub(super) fn write_member(
    store: &ChannelStore,
    registry: &mut AgentRegistry,
    channel_id: &str,
    member: &MemberRecord,
    own: Option<std::path::PathBuf>,
) -> anyhow::Result<()> {
    let child_id = member.agent_id;
    let agent = registry
        .find(child_id)
        .with_context(|| format!("{} is not registered", child_id.to_hex()))?;
    // Always one placement, so the batch carries the child's row even
    // when its folder is its own already.
    let placement = AgentPlacement {
        agent_id: child_id,
        project_id: agent.project_id.clone(),
        folder: own
            .or_else(|| agent.folder.clone())
            .or_else(|| registry.project_folder(child_id)),
    };
    registry.place_agents(&[placement], |agents, rows| {
        let mut batch = WriteBatch::default();
        stage_rows(agents, rows, &mut batch)
            .with_context(|| format!("staging the agent row of {}", child_id.to_hex()))?;
        store
            .stage_member(channel_id, member, &mut batch)
            .with_context(|| format!("staging {} in channel {channel_id}", child_id.to_hex()))?;
        store
            .write(batch)
            .with_context(|| format!("adding {} to channel {channel_id}", child_id.to_hex()))
    })?;
    Ok(())
}

/// Start a new member of the channel the agent `coordinator` runs (or
/// leads part of, [`super::leads`]): an
/// instance of `definition` at the top of the channel's project, working
/// in the folder the coordinator works in ([`AgentRegistry::member_draft`]).
/// It runs where the channel's placement says; see [`add_agent_placed`].
///
/// # Errors
/// As [`add_agent_placed`].
pub(crate) fn add_agent(
    hub: &AgentHub,
    coordinator: AgentId,
    definition: &str,
) -> anyhow::Result<RegisteredAgent> {
    add_agent_placed(hub, coordinator, definition, None)
}

/// [`add_agent`], the member running where `chosen` says when given, else
/// where the channel's placement does. A `chosen` placement is kept on
/// its member row, so it holds for its later work and across restarts.
///
/// Its agent row and its member row land in one batch, and it joins the
/// registry only once they did. As in [`join_parent_channel`], the
/// registry lock is held from reading the channel to updating
/// [`AgentHub::hidden_members`], and the reads and the write are
/// synchronous: callers on the async runtime run it on a blocking thread.
/// A member that runs in the cloud goes on [`AgentHub::cloud_starts`], so
/// the loop moves it to a machine before the work it is started for; one
/// that runs here gets a worktree of its own. On a local hub a lead runs here, wherever
/// the channel's members do, and in no worktree: it only runs members, as
/// the coordinator does.
///
/// # Errors
/// Returns an error if there is no channel store, `coordinator` neither
/// runs nor leads in a channel, the channel is archived, the cloud is
/// chosen for a channel without
/// a project a machine could start from, or the store cannot be read or
/// written. Nothing is registered on error.
pub(crate) fn add_agent_placed(
    hub: &AgentHub,
    coordinator: AgentId,
    definition: &str,
    chosen: Option<ChannelPlacement>,
) -> anyhow::Result<RegisteredAgent> {
    let Some(store) = hub.channels.as_ref() else {
        bail!("channels are not available without the agent database");
    };
    let mut registry = lock(&hub.registry);
    let (channel_id, channel) = open_channel_run_by(store, &registry, coordinator)?;
    let lead = is_lead(Some(definition));
    let (chosen, placement) = member_placement(hub, lead, chosen, &channel)?;
    if chosen == Some(ChannelPlacement::Cloud) && !has_known_project(&registry, &channel) {
        bail!(
            "#{} has no project, so a cloud machine has nothing to start from; leave \
             `placement` out, or give the channel a project first",
            channel.slug
        );
    }
    let mut draft = registry.member_draft(definition, coordinator);
    if placement != ChannelPlacement::Cloud && !lead {
        give_own_folder(&registry, &mut draft, definition)?;
    }
    let member = MemberRecord {
        agent_id: draft.agent_id(),
        role: MemberRole::Agent,
        parent: Some(coordinator),
        joined_at: chrono::Utc::now(),
        placement: chosen,
    };
    let (agent, ()) = registry.add_with(draft, |agents, row| {
        let mut batch = WriteBatch::default();
        stage_rows(agents, vec![row], &mut batch)?;
        store
            .stage_member(&channel_id, &member, &mut batch)
            .with_context(|| format!("staging a new member of channel {channel_id}"))?;
        store
            .write(batch)
            .with_context(|| format!("adding a member to channel {channel_id}"))
    })?;
    let agent_id = agent.agent_id();
    note_new_member(hub, &mut registry, &channel, agent_id, placement);
    drop(registry);
    info!(
        channel_id = %channel_id,
        agent = %agent_id.to_hex(),
        %definition,
        ?placement,
        chosen = chosen.is_some(),
        "Started a new channel member"
    );
    Ok(agent)
}

/// Where a new member runs, as chosen and as it will: a lead here, with
/// the channel's members, unless chosen otherwise. On a cloud hub every
/// member, leads included, runs on a machine of its own, and choosing
/// here is refused.
///
/// # Errors
/// `chosen` is [`ChannelPlacement::Local`] on a cloud hub.
fn member_placement(
    hub: &AgentHub,
    lead: bool,
    chosen: Option<ChannelPlacement>,
    channel: &ChannelRecord,
) -> anyhow::Result<(Option<ChannelPlacement>, ChannelPlacement)> {
    if !hub.is_cloud_hub() {
        let chosen = lead.then_some(ChannelPlacement::Local).or(chosen);
        return Ok((chosen, chosen.unwrap_or(channel.placement)));
    }
    if chosen == Some(ChannelPlacement::Local) {
        bail!(
            "{}: leave `placement` out, and the member gets a machine of its own",
            crate::hub_mode::RUNS_NO_AGENTS
        );
    }
    Ok((chosen, ChannelPlacement::Cloud))
}

/// Keep what the hub holds in memory of `agent`, a new member of
/// `channel` that runs where `placement` says.
fn note_new_member(
    hub: &AgentHub,
    registry: &mut AgentRegistry,
    channel: &ChannelRecord,
    agent: AgentId,
    placement: ChannelPlacement,
) {
    registry.mark_channel_members([agent]);
    lock(&hub.channel_members).insert(agent);
    if !has_known_project(registry, channel) {
        lock(&hub.hidden_members).insert(agent);
    }
    if placement == ChannelPlacement::Cloud {
        lock(&hub.cloud_starts).insert(agent);
        lock(&hub.cloud_members).insert(agent);
    }
}

/// The id and row of the channel `coordinator` runs or is a lead in,
/// when it isn't archived.
fn open_channel_run_by(
    store: &ChannelStore,
    registry: &AgentRegistry,
    coordinator: AgentId,
) -> anyhow::Result<(String, ChannelRecord)> {
    let channel_id = store
        .channel_of(&coordinator)
        .with_context(|| format!("reading the channel of {}", coordinator.to_hex()))?
        .with_context(|| format!("{} is in no channel", coordinator.to_hex()))?;
    let channel = store
        .get(&channel_id)
        .with_context(|| format!("reading channel {channel_id}"))?
        .with_context(|| format!("channel {channel_id} is missing"))?;
    if channel.coordinator != coordinator && !is_lead_agent(registry, coordinator) {
        bail!(
            "only the coordinator of #{} or a lead in it adds members",
            channel.slug
        );
    }
    if channel.archived {
        bail!("#{} is archived", channel.slug);
    }
    Ok((channel_id, channel))
}

/// [`join_parent_channel`] for a spawn path, with the parent `child` was
/// registered under; logs a failure and carries on, since the child runs
/// whether or not it joined. Does nothing for an agent without a parent.
pub(crate) fn join_or_warn(hub: &AgentHub, child: &RegisteredAgent) {
    let Some(parent) = child.parent.as_deref().map(derive_agent_id) else {
        return;
    };
    if let Err(error) = join_parent_channel(hub, parent, child) {
        warn!(
            parent = %parent.to_hex(),
            agent = %child.agent_id().to_hex(),
            error = %format!("{error:#}"),
            "Could not add a spawned agent to its parent's channel"
        );
    }
}
