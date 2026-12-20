//! Who an agent is, the channel it is in and the peers it can reach.

use super::*;

/// An agent as the inbox names it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Named {
    pub agent_id: AgentId,
    pub code: Option<String>,
    pub name: String,
    pub definition: Option<String>,
}

impl Named {
    pub(super) fn of(agent: &RegisteredAgent) -> Self {
        Self {
            agent_id: agent.agent_id(),
            code: agent.code.clone(),
            name: agent.name.clone(),
            definition: agent.definition.clone(),
        }
    }

    /// Its code, else its name.
    pub(super) fn short(&self) -> &str {
        self.code.as_deref().unwrap_or(&self.name)
    }

    /// `REN4 (rust-engineer #4)`, or its name when it has no code.
    pub(super) fn full(&self) -> String {
        match &self.code {
            Some(code) => format!("{code} ({})", self.name),
            None => self.name.clone(),
        }
    }

    /// Whether it answers requests on its own: every agent but a
    /// coordinator, whose words go to its channel.
    pub(super) fn answers(&self) -> bool {
        self.definition.as_deref() != Some(COORDINATOR_DEFINITION)
    }
}

/// How a peer is related to the agent reaching it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Relation {
    /// The coordinator of the agent's channel
    Coordinator,
    /// Another member of the agent's channel
    Member,
    /// A top-level agent of the agent's project
    Project,
}

impl Relation {
    pub(super) const fn as_str(self) -> &'static str {
        match self {
            Self::Coordinator => "coordinator",
            Self::Member => "member",
            Self::Project => "project",
        }
    }
}

/// An agent another can reach through its inbox.
#[derive(Debug, Clone)]
pub(crate) struct Peer {
    pub agent: Named,
    pub relation: Relation,
}

/// Fewest hex characters of an agent id that may name a peer, as the
/// agent host takes for an agent of the caller's own tree.
const ID_PREFIX_CHARS: usize = 8;

/// Who an agent is, the channel it is in and the peers it can reach.
#[derive(Debug, Clone)]
pub(crate) struct Circle {
    pub me: Named,
    /// The slug of the agent's channel, and whether it coordinates it
    pub channel: Option<(String, bool)>,
    pub peers: Vec<Peer>,
}

impl Circle {
    /// Whether the agent coordinates its channel.
    pub(crate) fn coordinates(&self) -> bool {
        matches!(self.channel, Some((_, true)))
    }

    /// The peer `target` names: by code, hex id or name (any case), with
    /// `coordinator` naming the channel's coordinator. An id may be cut
    /// short ([`Self::by_id_prefix`]).
    pub(crate) fn find(&self, target: &str) -> Option<&Peer> {
        let target = target.trim().trim_start_matches('@');
        if target.eq_ignore_ascii_case("coordinator") {
            return self.coordinator();
        }
        let hex = target.to_ascii_lowercase();
        let exact = self.peers.iter().find(|peer| {
            peer.agent
                .code
                .as_deref()
                .is_some_and(|code| code.eq_ignore_ascii_case(target))
                || peer.agent.agent_id.to_hex() == hex
                || peer.agent.name.eq_ignore_ascii_case(target)
        });
        exact.or_else(|| self.by_id_prefix(&hex))
    }

    /// The one peer whose hex id starts with `prefix`, of
    /// [`ID_PREFIX_CHARS`] hex characters or more: logs and tool results
    /// print an id cut to 16, and that is what agents pass on. `None`
    /// when several peers share it.
    fn by_id_prefix(&self, prefix: &str) -> Option<&Peer> {
        if prefix.len() < ID_PREFIX_CHARS || !prefix.bytes().all(|b| b.is_ascii_hexdigit()) {
            return None;
        }
        let mut found = self
            .peers
            .iter()
            .filter(|peer| peer.agent.agent_id.to_hex().starts_with(prefix));
        found.next().filter(|_| found.next().is_none())
    }

    pub(super) fn coordinator(&self) -> Option<&Peer> {
        self.peers
            .iter()
            .find(|peer| peer.relation == Relation::Coordinator)
    }

    pub(super) fn slug(&self) -> &str {
        self.channel.as_ref().map_or("", |(slug, _)| slug.as_str())
    }
}

/// The member of the channel `coordinator` runs that `target` names (by
/// code, name or hex id), and its code or name.
///
/// # Errors
/// Why not: `coordinator` runs no channel, or `target` names no member
/// of its channel (another channel's, the coordinator itself, a project
/// agent).
pub(crate) async fn channel_member(
    hub: &Arc<AgentHub>,
    coordinator: AgentId,
    target: &str,
) -> Result<(AgentId, String), String> {
    let not_coordinator = || "only a channel's coordinator acts on its members".to_string();
    let circle = circle(hub, coordinator).await.ok_or_else(not_coordinator)?;
    if !circle.coordinates() {
        return Err(not_coordinator());
    }
    let Some(peer) = circle.find(target) else {
        return Err(format!(
            "no member of your channel is named `{}`",
            target.trim()
        ));
    };
    if peer.relation != Relation::Member {
        return Err(format!(
            "{} is not a member of your channel",
            peer.agent.full()
        ));
    }
    Ok((peer.agent.agent_id, peer.agent.short().to_string()))
}

/// Whether `caller` coordinates a channel.
pub(crate) async fn coordinates(hub: &Arc<AgentHub>, caller: AgentId) -> bool {
    circle(hub, caller)
        .await
        .is_some_and(|circle| circle.coordinates())
}

/// The archived member of the channel `coordinator` runs that `target`
/// names (by code, name or hex id), and its code or name: what
/// [`channel_member`] finds among the archived.
///
/// # Errors
/// Why not: `coordinator` runs no channel, or `target` names no archived
/// member of its channel.
pub(crate) async fn archived_member(
    hub: &Arc<AgentHub>,
    coordinator: AgentId,
    target: &str,
) -> Result<(AgentId, String), String> {
    let hub = Arc::clone(hub);
    let target = target.trim().trim_start_matches('@').to_string();
    tokio::task::spawn_blocking(move || find_archived(&hub, coordinator, &target))
        .await
        .unwrap_or_else(|error| Err(format!("its channel couldn't be read: {error}")))
}

/// [`archived_member`], reading the channel store synchronously.
fn find_archived(
    hub: &AgentHub,
    coordinator: AgentId,
    target: &str,
) -> Result<(AgentId, String), String> {
    let not_coordinator = || "only a channel's coordinator acts on its members".to_string();
    let (channel, members) = read_channel(hub, coordinator).ok_or_else(not_coordinator)?;
    let registry = lock(&hub.registry);
    let teams = channels::Teams::of(&registry, &channel, &members);
    if !teams.runs(coordinator) {
        return Err(not_coordinator());
    }
    let hex = target.to_ascii_lowercase();
    let named = |agent: &&RegisteredAgent| {
        agent
            .code
            .as_deref()
            .is_some_and(|code| code.eq_ignore_ascii_case(target))
            || agent.agent_id().to_hex() == hex
            || agent.name.eq_ignore_ascii_case(target)
    };
    let found = members
        .iter()
        .filter(|record| {
            record.agent_id != coordinator
                && teams.boss(record.agent_id) == coordinator
                && channels::is_channel_agent(&registry, record)
        })
        .filter_map(|record| registry.find(record.agent_id))
        .find(named)
        .map(Named::of)
        .ok_or_else(|| format!("no member of your channel is named `{target}`"))?;
    let archived = registry
        .find(found.agent_id)
        .is_some_and(|agent| agent.archived);
    if !archived {
        return Err(format!("{} isn't archived", found.full()));
    }
    Ok((found.agent_id, found.short().to_string()))
}

/// The channel `member` is a member of, by id, with its coordinator and
/// the member's boss: the lead that started it, else the coordinator
/// ([`channels::Teams::boss`]). `None` for a coordinator, a member's
/// subagent, an agent in no channel, or when the channel can't be read
/// (logged). Reads the channel store synchronously, as [`circle_of`] does.
pub(crate) fn member_channel(
    hub: &AgentHub,
    member: AgentId,
) -> Option<(String, AgentId, AgentId)> {
    let (channel, members) = read_channel(hub, member)?;
    let registry = lock(&hub.registry);
    let joined = members
        .iter()
        .any(|record| record.agent_id == member && channels::is_channel_agent(&registry, record));
    let boss = channels::Teams::of(&registry, &channel, &members).boss(member);
    (joined && channel.coordinator != member).then_some((channel.id, channel.coordinator, boss))
}

/// The circle of `caller`; `None` for an agent the registry doesn't have,
/// a channel member's subagent, or an agent in no channel that another
/// spawned. A channel's own agents always have one, however they joined
/// ([`channels::is_channel_agent`]): the channel decides, not the spawn
/// tree. Reads the channel store synchronously: on the async runtime use
/// [`circle`].
pub(crate) fn circle_of(hub: &AgentHub, caller: AgentId) -> Option<Circle> {
    let channel = read_channel(hub, caller);
    let registry = lock(&hub.registry);
    let hidden = lock(&hub.hidden_members);
    circle_in(&registry, &hidden, caller, channel.as_ref())
}

/// The circle of each of `agents` that has one ([`circle_of`]), reading
/// each channel they are in once and locking the registry once for them
/// all. Reads the channel store synchronously, as [`circle_of`] does.
pub(crate) fn circles_of(hub: &AgentHub, agents: &[AgentId]) -> Vec<(AgentId, Circle)> {
    let mut channels: HashMap<String, Option<(ChannelRecord, Vec<MemberRecord>)>> = HashMap::new();
    let mut theirs: Vec<(AgentId, Option<String>)> = Vec::with_capacity(agents.len());
    for &agent in agents {
        let channel_id = channel_id_of(hub, agent);
        if let Some(id) = channel_id.as_ref().filter(|id| !channels.contains_key(*id)) {
            channels.insert(id.clone(), read_members(hub, agent, id));
        }
        theirs.push((agent, channel_id));
    }
    let registry = lock(&hub.registry);
    let hidden = lock(&hub.hidden_members);
    theirs
        .into_iter()
        .filter_map(|(agent, channel_id)| {
            let channel = channel_id.and_then(|id| channels.get(&id)?.as_ref());
            Some((agent, circle_in(&registry, &hidden, agent, channel)?))
        })
        .collect()
}

/// The circle of `caller` ([`circle_of`]), with the registry and the
/// hidden members locked, `channel` being the one it is in with its
/// members.
fn circle_in(
    registry: &AgentRegistry,
    hidden: &HashSet<AgentId>,
    caller: AgentId,
    channel: Option<&(ChannelRecord, Vec<MemberRecord>)>,
) -> Option<Circle> {
    let me = registry.find(caller)?;
    let in_channel = channel.is_some_and(|(channel, members)| {
        channel.coordinator == caller
            || members.iter().any(|member| {
                member.agent_id == caller && channels::is_channel_agent(registry, member)
            })
    });
    // A member's subagent is no channel agent: it reaches what its own
    // tree does, as before.
    let channel = channel.filter(|_| in_channel);
    if !in_channel && !registry.is_top_level_agent(caller) {
        return None;
    }
    let mut peers: Vec<Peer> = Vec::new();
    let mut slot = None;
    if let Some((channel, members)) = channel {
        let teams = channels::Teams::of(registry, channel, members);
        let coordinates = teams.runs(caller);
        slot = Some((channel.slug.clone(), coordinates));
        peers = channel_peers(registry, &teams, caller, members);
        if coordinates {
            return Some(Circle {
                me: Named::of(me),
                channel: slot,
                peers,
            });
        }
    }
    if let Some(project) = me
        .project_id
        .as_deref()
        .filter(|_| !hidden.contains(&caller))
    {
        add_project_peers(registry, hidden, caller, project, &mut peers);
    }
    Some(Circle {
        me: Named::of(me),
        channel: slot,
        peers,
    })
}

/// The channel `agent` is in, if it isn't archived, with its members;
/// `None` when it can't be read (logged).
fn read_channel(hub: &AgentHub, agent: AgentId) -> Option<(ChannelRecord, Vec<MemberRecord>)> {
    let channel_id = channel_id_of(hub, agent)?;
    read_members(hub, agent, &channel_id)
}

/// The channel `agent` is in, archived or not, to name it by; `None` for
/// an agent in none, or when it can't be read (logged). Reads the channel
/// store synchronously, as [`circle_of`] does.
pub(crate) fn agent_channel(hub: &AgentHub, agent: AgentId) -> Option<ChannelRecord> {
    let channel_id = channel_id_of(hub, agent)?;
    let store = hub.channels.as_ref()?;
    store.get(&channel_id).unwrap_or_else(|error| {
        warn!(agent = %agent.to_hex(), %error, "Could not read an agent's channel to name it");
        None
    })
}

/// The id of the channel `agent` is in, when it is a channel member;
/// `None` when it can't be read (logged).
fn channel_id_of(hub: &AgentHub, agent: AgentId) -> Option<String> {
    if !lock(&hub.channel_members).contains(&agent) {
        return None;
    }
    let store = hub.channels.as_ref()?;
    store.channel_of(&agent).unwrap_or_else(|error| {
        warn!(agent = %agent.to_hex(), %error, "Could not read an agent's channel for its peers");
        None
    })
}

/// Channel `channel_id`, `agent`'s, if it isn't archived, with its
/// members; `None` when it can't be read (logged).
fn read_members(
    hub: &AgentHub,
    agent: AgentId,
    channel_id: &str,
) -> Option<(ChannelRecord, Vec<MemberRecord>)> {
    let store = hub.channels.as_ref()?;
    let read = || -> Result<_, aura_store_db::ChannelError> {
        let Some(channel) = store.get(channel_id)?.filter(|c| !c.archived) else {
            return Ok(None);
        };
        let members = store.members(&channel.id)?;
        Ok(Some((channel, members)))
    };
    read().unwrap_or_else(|error| {
        warn!(agent = %agent.to_hex(), %error, "Could not read an agent's channel for its peers");
        None
    })
}

/// The `members` of a channel, in `teams`, that `caller` reaches: of the
/// channel's own agents ([`channels::is_channel_agent`]) but itself and
/// the archived, wherever in the spawn tree they were registered, its
/// boss as its coordinator, the members it runs, and, unless it runs
/// members, those beside it under the same boss.
///
/// The channel's coordinator is reached even when the registry has it
/// archived: the channel is not (its caller read it as live), so the
/// coordinator still runs it and takes its members' reports, and their
/// prompts name it as whom to message. Leaving it out made every
/// `send_to_agent` to it fail as an unknown agent, here and from a cloud
/// machine, whose directory is built from these peers.
fn channel_peers(
    registry: &AgentRegistry,
    teams: &channels::Teams,
    caller: AgentId,
    members: &[MemberRecord],
) -> Vec<Peer> {
    let boss = teams.boss(caller);
    let runs = teams.runs(caller);
    let mut peers = Vec::new();
    for member in members {
        if member.agent_id == caller || !channels::is_channel_agent(registry, member) {
            continue;
        }
        let theirs = teams.boss(member.agent_id);
        let reached = member.agent_id == boss || theirs == caller || (!runs && theirs == boss);
        let runs_channel = teams.coordinates(member.agent_id);
        let Some(agent) = registry
            .find(member.agent_id)
            .filter(|agent| reached && (runs_channel || !agent.archived))
        else {
            continue;
        };
        let relation = if member.agent_id == boss {
            Relation::Coordinator
        } else {
            Relation::Member
        };
        peers.push(Peer {
            agent: Named::of(agent),
            relation,
        });
    }
    peers
}

/// Add to `peers` the top-level agents of `project` that `caller` reaches
/// and that aren't among them yet: none that is archived, removed, a
/// coordinator, a compare run or arm, or `hidden`.
fn add_project_peers(
    registry: &AgentRegistry,
    hidden: &HashSet<AgentId>,
    caller: AgentId,
    project: &str,
    peers: &mut Vec<Peer>,
) {
    let listed: HashSet<AgentId> = peers.iter().map(|peer| peer.agent.agent_id).collect();
    for agent in registry.agents() {
        let id = agent.agent_id();
        let reachable = id != caller
            && !agent.archived
            && !agent.removed
            && agent.project_id.as_deref() == Some(project)
            && agent.definition.as_deref() != Some(COORDINATOR_DEFINITION)
            && !agent.is_compare()
            && !agent.is_compare_arm()
            && !hidden.contains(&id)
            && registry.is_top_level_agent(id)
            && !listed.contains(&id);
        if reachable {
            peers.push(Peer {
                agent: Named::of(agent),
                relation: Relation::Project,
            });
        }
    }
}

/// [`circle_of`] off the async runtime.
pub(crate) async fn circle(hub: &Arc<AgentHub>, caller: AgentId) -> Option<Circle> {
    let hub = Arc::clone(hub);
    match tokio::task::spawn_blocking(move || circle_of(&hub, caller)).await {
        Ok(circle) => circle,
        Err(error) => {
            warn!(%error, "Could not look up an agent's peers");
            None
        }
    }
}
