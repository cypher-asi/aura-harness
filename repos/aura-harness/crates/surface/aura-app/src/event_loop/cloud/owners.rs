//! Only the user who placed a cloud agent manages it. A machine placed
//! by this computer's local profile stays manageable after a ZID sign-in.

use super::*;

/// The grant identifies a cloud hub's user. `Local` represents no signed-in
/// user for display only; it is not proof of authority on a cloud hub.
pub(super) fn current(state: &LoopState<'_>) -> aura_core_auth::Owner {
    resolve(
        state.hub.is_cloud_hub(),
        || crate::hub_access::client().map(|api| api.identity().user.clone()),
        || state.auth.owner(),
    )
}

fn resolve(
    cloud: bool,
    grant_user: impl FnOnce() -> Option<String>,
    desktop: impl FnOnce() -> aura_core_auth::Owner,
) -> aura_core_auth::Owner {
    if !cloud {
        return desktop();
    }
    match grant_user() {
        Some(user_id) if !user_id.trim().is_empty() => aura_core_auth::Owner::Zid { user_id },
        _ => aura_core_auth::Owner::Local,
    }
}

/// Why the user signed in here may not manage cloud agent `agent`: only
/// the user who placed it can move, pull, sleep, wake, archive or talk
/// to it.
pub(super) fn foreign_owner(
    state: &LoopState<'_>,
    hub: &CloudHub,
    agent: AgentId,
) -> Option<String> {
    let owner = hub.owner_of(agent)?;
    let current = current(state);
    // Local manages local machines on desktop, but a missing grant must
    // never confer that permission on a cloud hub.
    if state.hub.is_cloud_hub() && current == aura_core_auth::Owner::Local {
        return Some("Cloud hub identity unavailable; cannot manage this agent.".to_string());
    }
    refusal_for(&owner, hub.owner_name_of(agent), &current)
}

/// The notice when `current` is not `owner` (named `owner_name`).
pub(super) fn refusal_for(
    owner: &aura_core_auth::Owner,
    owner_name: Option<String>,
    current: &aura_core_auth::Owner,
) -> Option<String> {
    // The local profile is this computer before a ZID sign-in, so the
    // signed-in user can still wake, kill and replace those machines.
    if current.manages(owner) {
        return None;
    }
    let name = owner_name.unwrap_or_else(|| match owner {
        aura_core_auth::Owner::Local => "this machine's local profile".to_string(),
        aura_core_auth::Owner::Zid { .. } => "another user".to_string(),
    });
    Some(format!("Placed by {name}; sign in as {name} to manage it."))
}

/// Why `agents` may not be archived by the user signed in here: one of
/// them is another user's cloud agent.
pub(in crate::event_loop) fn archive_refusal(
    state: &LoopState<'_>,
    agents: &[AgentId],
) -> Option<String> {
    let hub = state.cloud.hub()?;
    agents
        .iter()
        .find_map(|agent| foreign_owner(state, &hub, *agent))
}

#[cfg(test)]
mod tests {
    use super::resolve;
    use aura_core_auth::Owner;

    #[test]
    fn cloud_owner_never_reads_desktop_auth() {
        let desktop = || panic!("cloud hub read desktop auth");
        let user_id = String::from("grant-user");
        let owner = resolve(true, || Some(user_id.clone()), desktop);
        assert_eq!(owner, Owner::Zid { user_id });
        for missing in [None, Some(String::from("  "))] {
            assert_eq!(resolve(true, || missing, desktop), Owner::Local);
        }
    }

    #[test]
    fn desktop_owner_does_not_read_the_grant() {
        let owner = Owner::Zid {
            user_id: String::from("desktop-user"),
        };
        let current = resolve(false, || panic!("desktop read hub grant"), || owner.clone());
        assert_eq!(current, owner);
    }
}
