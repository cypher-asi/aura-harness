//! Persist a member's local placement and give it an isolated checkout.
use super::*;

pub(in crate::event_loop) fn prepare(hub: &AgentHub, agent: AgentId) -> anyhow::Result<()> {
    let Some(store) = &hub.channels else {
        return Ok(());
    };
    let Some(channel) = store.channel_of(&agent)? else {
        return Ok(());
    };
    let Some(mut member) = store
        .members(&channel)?
        .into_iter()
        .find(|m| m.agent_id == agent)
    else {
        return Ok(());
    };
    let mut registry = lock(&hub.registry);
    let found = registry
        .find(agent)
        .context("member is missing from registry")?;
    let own = if member.role == MemberRole::Agent && !is_lead(found.definition.as_deref()) {
        crate::isolation::member::member_folder(
            registry.data_dir(),
            registry.project_folder(agent).as_deref(),
            found.definition.as_deref(),
            &agent.to_hex(),
        )?
    } else {
        None
    };
    member.placement = Some(ChannelPlacement::Local);
    super::join::write_member(store, &mut registry, &channel, &member, own)?;
    lock(&hub.cloud_members).remove(&agent);
    lock(&hub.cloud_starts).remove(&agent);
    Ok(())
}

/// After a bulk handback, newly assigned members should also stay local.
pub(in crate::event_loop) fn default_here(hub: &AgentHub, agent: AgentId) -> anyhow::Result<()> {
    let Some(store) = &hub.channels else {
        return Ok(());
    };
    let Some(channel) = store.channel_of(&agent)? else {
        return Ok(());
    };
    store.update(
        &channel,
        ChannelUpdate {
            placement: Some(ChannelPlacement::Local),
            ..ChannelUpdate::default()
        },
        chrono::Utc::now(),
    )?;
    Ok(())
}
