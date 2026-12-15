//! Leads: the coordinator assigns a part of the work to a lead, which
//! assigns it to members of its own, hears from them, and reaches no one
//! else's.

use super::super::peers::circle_of;
use super::super::*;
use super::support::{code_of, new_channel, to_member, to_new};
use crate::agent_definitions::LEAD_DEFINITION;
use crate::event_loop::channels::create_channel;
use crate::event_loop::subagents::tests::{fixture, Fixture};
use aura_store_db::MemberRole;

/// The channel `#site` with a lead the coordinator assigned the backend
/// to, a member the lead assigned a crate to, and a member the
/// coordinator assigned the docs to.
struct Site {
    fixture: Fixture,
    channel: ChannelRecord,
    lead: AgentId,
    under_lead: AgentId,
    under_root: AgentId,
}

/// The member of `channel` that isn't one of `before`.
fn newest(fixture: &Fixture, channel: &ChannelRecord, before: &[AgentId]) -> AgentId {
    let store = fixture.hub.channels.as_ref().unwrap();
    store
        .members(&channel.id)
        .unwrap()
        .into_iter()
        .map(|member| member.agent_id)
        .find(|agent| !before.contains(agent))
        .unwrap()
}

async fn site() -> Site {
    let mut fixture = fixture("unused");
    let channel = create_channel(&fixture.hub, new_channel("site", None))
        .await
        .unwrap();
    let root = channel.coordinator;
    let brief = "Build the backend: crates/server/** and crates/db/**.";
    assign(
        &fixture.hub,
        root,
        to_new(LEAD_DEFINITION, "Backend", brief),
    )
    .await
    .unwrap();
    let lead = newest(&fixture, &channel, &[root]);
    fixture.drain_commands();
    let brief = "Add the users table.";
    assign(&fixture.hub, lead, to_new("rust-engineer", "Users", brief))
        .await
        .unwrap();
    let under_lead = newest(&fixture, &channel, &[root, lead]);
    fixture.drain_commands();
    let brief = "Write the docs.";
    assign(&fixture.hub, root, to_new("engineer", "Docs", brief))
        .await
        .unwrap();
    let under_root = newest(&fixture, &channel, &[root, lead, under_lead]);
    fixture.drain_commands();
    Site {
        fixture,
        channel,
        lead,
        under_lead,
        under_root,
    }
}

/// How `circle` relates to `agent`, when it reaches it.
fn relation(circle: &Circle, agent: AgentId) -> Option<Relation> {
    circle
        .peers
        .iter()
        .find(|peer| peer.agent.agent_id == agent)
        .map(|peer| peer.relation)
}

#[tokio::test]
async fn a_lead_starts_full_members_of_the_channel_that_answer_to_it() {
    let site = site().await;
    let hub = &site.fixture.hub;
    let root = site.channel.coordinator;
    let store = hub.channels.as_ref().unwrap();
    let members = store.members(&site.channel.id).unwrap();
    let row = members
        .iter()
        .find(|member| member.agent_id == site.under_lead)
        .unwrap();
    assert_eq!(row.role, MemberRole::Agent, "a full member of the channel");
    assert_eq!(row.parent, Some(site.lead));
    let lead_row = members.iter().find(|m| m.agent_id == site.lead).unwrap();
    assert_eq!(
        lead_row.placement,
        Some(aura_store_db::ChannelPlacement::Local),
        "a lead runs where its tools are, on this computer"
    );
    assert_eq!(
        member_channel(hub, site.under_lead),
        Some((site.channel.id.clone(), root, site.lead))
    );
    assert_eq!(
        member_channel(hub, site.lead),
        Some((site.channel.id.clone(), root, root))
    );
}

#[tokio::test]
async fn a_lead_and_the_coordinator_each_reach_only_the_members_they_run() {
    let site = site().await;
    let hub = &site.fixture.hub;
    let root = site.channel.coordinator;
    let peer = relation;
    let lead = circle_of(hub, site.lead).unwrap();
    assert!(lead.coordinates(), "a lead assigns, as a coordinator does");
    assert_eq!(peer(&lead, root), Some(Relation::Coordinator));
    assert_eq!(peer(&lead, site.under_lead), Some(Relation::Member));
    assert_eq!(peer(&lead, site.under_root), None, "not one of its members");

    let member = circle_of(hub, site.under_lead).unwrap();
    assert!(!member.coordinates());
    assert_eq!(
        member.coordinator().map(|peer| peer.agent.agent_id),
        Some(site.lead),
        "its reports go to its lead"
    );
    assert_eq!(peer(&member, root), None, "it doesn't reach past its lead");

    let coordinator = circle_of(hub, root).unwrap();
    assert_eq!(peer(&coordinator, site.lead), Some(Relation::Member));
    assert_eq!(peer(&coordinator, site.under_root), Some(Relation::Member));
    assert_eq!(
        peer(&coordinator, site.under_lead),
        None,
        "the lead's to run"
    );
}

#[tokio::test]
async fn neither_a_lead_nor_the_coordinator_assigns_to_the_others_members() {
    let site = site().await;
    let hub = &site.fixture.hub;
    let root = site.channel.coordinator;
    let docs = code_of(&site.fixture, site.under_root);
    let users = code_of(&site.fixture, site.under_lead);

    let refused = assign(hub, site.lead, to_member(&docs, "More docs"))
        .await
        .unwrap_err();
    assert!(refused.contains("has no member"), "{refused}");
    let refused = assign(hub, root, to_member(&users, "More users"))
        .await
        .unwrap_err();
    assert!(refused.contains("has no member"), "{refused}");

    assign(hub, site.lead, to_member(&users, "Add an index too."))
        .await
        .unwrap();
    assert!(channel_member(hub, site.lead, &users).await.is_ok());
    assert!(channel_member(hub, root, &users).await.is_err());
}
