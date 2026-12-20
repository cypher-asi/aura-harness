//! Leads: members of a channel that run one part of its work with members
//! of their own, so a channel grows past what one coordinator can follow.
//!
//! A lead is an instance of [`LEAD_DEFINITION`] that the channel's
//! coordinator (or another lead) started with `assign`. Its members are
//! the channel members it started: their member row's `parent` is the
//! lead. Every member answers to its boss ([`Teams::boss`]): the lead
//! that started it, else the channel's coordinator. A coordinator or a
//! lead reaches, assigns to and hears from only the members it runs; a
//! member reaches its boss and the members beside it.

use super::*;
use crate::agent_definitions::LEAD_DEFINITION;

/// Whether `definition` is a lead's.
pub(crate) fn is_lead(definition: Option<&str>) -> bool {
    definition == Some(LEAD_DEFINITION)
}

/// Whether `definition` runs members rather than doing work: the
/// coordinator's or a lead's.
pub(crate) fn runs_members(definition: Option<&str>) -> bool {
    is_coordinator(definition) || is_lead(definition)
}

/// Whether the agent `agent` is a lead.
pub(crate) fn is_lead_agent(registry: &AgentRegistry, agent: AgentId) -> bool {
    registry
        .find(agent)
        .is_some_and(|found| is_lead(found.definition.as_deref()))
}

/// Whether the agent `agent_id` runs members ([`runs_members`]).
pub(crate) fn runs_members_agent(hub: &AgentHub, agent_id: AgentId) -> bool {
    lock(&hub.registry)
        .find(agent_id)
        .is_some_and(|agent| runs_members(agent.definition.as_deref()))
}

/// Who each member of a channel answers to.
pub(crate) struct Teams {
    coordinator: AgentId,
    bosses: HashMap<AgentId, AgentId>,
    leads: HashSet<AgentId>,
}

impl Teams {
    /// The teams of `channel`, whose members are `members`.
    pub(crate) fn of(
        registry: &AgentRegistry,
        channel: &ChannelRecord,
        members: &[MemberRecord],
    ) -> Self {
        let leads: HashSet<AgentId> = members
            .iter()
            .filter(|member| member.role == MemberRole::Agent)
            .map(|member| member.agent_id)
            .filter(|agent| is_lead_agent(registry, *agent))
            .collect();
        let bosses = members
            .iter()
            .filter_map(|member| {
                let parent = member.parent?;
                (parent != member.agent_id && leads.contains(&parent))
                    .then_some((member.agent_id, parent))
            })
            .collect();
        Self {
            coordinator: channel.coordinator,
            bosses,
            leads,
        }
    }

    /// Who `agent` answers to: the lead that started it, else the
    /// channel's coordinator (itself, for the coordinator).
    pub(crate) fn boss(&self, agent: AgentId) -> AgentId {
        self.bosses.get(&agent).copied().unwrap_or(self.coordinator)
    }

    /// Whether `agent` runs members: the coordinator or a lead.
    pub(crate) fn runs(&self, agent: AgentId) -> bool {
        agent == self.coordinator || self.leads.contains(&agent)
    }

    /// Whether `agent` is the channel's coordinator, not a lead.
    pub(crate) fn coordinates(&self, agent: AgentId) -> bool {
        agent == self.coordinator
    }

    pub(crate) fn is_lead(&self, agent: AgentId) -> bool {
        self.leads.contains(&agent)
    }

    /// Everyone under the lead `lead`: its members, theirs if they lead,
    /// and so on down.
    fn under(&self, lead: AgentId) -> HashSet<AgentId> {
        let mut found = HashSet::new();
        let mut bosses = vec![lead];
        while let Some(boss) = bosses.pop() {
            for (&agent, &theirs) in &self.bosses {
                if theirs == boss && agent != lead && found.insert(agent) && self.is_lead(agent) {
                    bosses.push(agent);
                }
            }
        }
        found
    }
}

/// How a lead works, ahead of [`super::prompt::COORDINATOR_RULES`] in its
/// `<channel>` block.
const LEAD_RULES: &str = "\
How you lead:
- You run one part of the channel's work, the one your assignment names, with members of your \
own. The rules below are a coordinator's, and hold for you, but for these.
- What you write goes to your boss, never to the channel or the user. Your first turn's last words \
are your report on the assignment: say in a line what you started. Once your whole part has \
landed, or only the user can unblock it, send your boss one short report with `send_to_agent`: \
what landed and what is still open. Don't relay each member's report.
- The merge queue's entries and the user's checkout are your boss's: you can read the queue with \
`queue_status`, never steer it.
- Keep your members inside your part's paths. Work that belongs to another part goes back to your \
boss in a line.
";

/// The `<channel>` block of `agent_id`, a lead of `channel`.
pub(super) fn render_lead(
    registry: &AgentRegistry,
    agent_id: AgentId,
    channel: &ChannelRecord,
    members: &[MemberRecord],
) -> String {
    let teams = Teams::of(registry, channel, members);
    let boss = code_or_name(registry, teams.boss(agent_id));
    let mut out = String::from("<channel>\n");
    let _ = writeln!(
        out,
        "You are {}, a lead in the channel #{}: {}. {boss} gave you your part and is your boss.",
        super::prompt::label(registry, agent_id),
        channel.slug,
        channel.title
    );
    super::prompt::write_about(&mut out, registry, channel);
    if has_known_project(registry, channel) {
        out.push_str(super::prompt::CHECKOUTS_NOTE);
    }
    out.push_str(
        "Your members, and who is working on what, are at the top of each turn's message, in \
         <members_now>.\n",
    );
    out.push_str(LEAD_RULES);
    out.push_str(super::prompt::COORDINATOR_RULES);
    out.push_str(super::prompt::FILE_LINKS_RULE);
    out.push_str("</channel>");
    out
}

/// What the `<members_now>` line of the lead `lead` adds on its team:
/// how many work under it, and how many of them are working. `None` when
/// none does.
pub(super) fn team_note(
    teams: &Teams,
    registry: &AgentRegistry,
    lead: AgentId,
    states: &HashMap<AgentId, &'static str>,
) -> Option<String> {
    let team: Vec<AgentId> = teams
        .under(lead)
        .into_iter()
        .filter(|agent| registry.find(*agent).is_some_and(|found| !found.archived))
        .collect();
    if team.is_empty() {
        return None;
    }
    let working = team
        .iter()
        .filter(|agent| states.get(agent).copied() == Some(super::prompt::WORKING))
        .count();
    Some(format!(
        ", leads {} member(s), {working} working",
        team.len()
    ))
}
