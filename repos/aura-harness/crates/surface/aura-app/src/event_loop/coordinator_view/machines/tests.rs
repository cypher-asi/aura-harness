//! The machine tools' checks: what refuses a replace, the rate limit,
//! the loss gate, and whom a coordinator may act on.

use super::desk::{loss_gate, replace_refusal, MachineDesk, ReplaceFacts, REPLACE_EVERY};
use super::*;
use crate::event_loop::channels::{add_agent, create_channel};
use crate::event_loop::subagents::tests::{fixture, Fixture};
use aura_exec_tools::Sandbox;
use aura_exec_tools::ToolConfig;
use aura_store_db::NewChannel;
use std::time::Instant;

fn placed() -> ReplaceFacts {
    ReplaceFacts {
        placed: true,
        ..ReplaceFacts::default()
    }
}

#[test]
fn a_replace_is_refused_for_a_member_not_placed_busy_moving_or_starting() {
    assert_eq!(
        replace_refusal(&placed()),
        None,
        "an idle placed member may be"
    );
    let cases = [
        (ReplaceFacts::default(), "doesn't run on a cloud machine"),
        (
            ReplaceFacts {
                busy: true,
                ..placed()
            },
            "is working",
        ),
        (
            ReplaceFacts {
                moving: true,
                ..placed()
            },
            "moving",
        ),
        (
            ReplaceFacts {
                starting: true,
                ..placed()
            },
            "starting",
        ),
        (
            ReplaceFacts {
                foreign_owner: Some("Alice placed it".to_string()),
                ..placed()
            },
            "Alice",
        ),
        (
            ReplaceFacts {
                wait: Some(Duration::from_secs(25 * 60)),
                ..placed()
            },
            "try again in 25 min",
        ),
    ];
    for (facts, said) in cases {
        let why = replace_refusal(&facts).unwrap_or_default();
        assert!(why.contains(said), "{facts:?}: {why}");
    }
}

#[test]
fn a_member_is_replaced_at_most_once_an_hour() {
    let desk = MachineDesk::default();
    let member = AgentId::new([4; 32]);
    let other = AgentId::new([5; 32]);
    let now = Instant::now();
    assert_eq!(desk.may_replace(member, now), Ok(()));
    desk.note_replaced(member, now);
    let wait = desk.may_replace(member, now + Duration::from_secs(10 * 60));
    assert_eq!(wait, Err(Duration::from_secs(50 * 60)));
    assert_eq!(desk.may_replace(other, now), Ok(()), "per member");
    assert_eq!(desk.may_replace(member, now + REPLACE_EVERY), Ok(()));
    assert_eq!(
        desk.replaced_ago(member, now + Duration::from_secs(120)),
        Some(Duration::from_secs(120))
    );
}

fn work(uncommitted: &[&str], unpushed: &[&str], checked: bool) -> UnsavedWork {
    UnsavedWork {
        machine: "aura-rus200-41a7".to_string(),
        checked,
        unchecked_why: (!checked).then(|| "Connection refused (os error 111)".to_string()),
        uncommitted: uncommitted.iter().map(ToString::to_string).collect(),
        unpushed: unpushed.iter().map(ToString::to_string).collect(),
        ..UnsavedWork::default()
    }
}

#[test]
fn unsaved_work_refuses_a_replace_unless_the_loss_is_accepted() {
    assert_eq!(loss_gate(&work(&[], &[], true), false), Ok(()));
    let dirty = work(&[" M src/lib.rs"], &["1a2b3c4 wip"], true);
    let why = loss_gate(&dirty, false).unwrap_err();
    assert!(
        why.contains("1 uncommitted file(s) and 1 unpushed commit(s)"),
        "{why}"
    );
    assert!(why.contains("accept_loss"), "{why}");
    assert_eq!(loss_gate(&dirty, true), Ok(()));

    let unread = work(&[], &[], false);
    let why = loss_gate(&unread, false).unwrap_err();
    assert!(why.contains("couldn't be checked"), "{why}");
    assert!(why.contains("last sleep"), "{why}");
    assert_eq!(loss_gate(&unread, true), Ok(()));
}

#[test]
fn a_refusal_lists_what_would_be_lost() {
    let dirty = work(&[" M src/lib.rs"], &["1a2b3c4 wip"], true);
    let answer = ReplaceAnswer::Refused {
        why: "holds work".to_string(),
        unsaved: Some(dirty),
    };
    let result = replace_result("RUS200", answer);
    assert!(!result.ok);
    let body: Value = serde_json::from_slice(&result.stderr)
        .or_else(|_| serde_json::from_slice(&result.stdout))
        .unwrap();
    assert_eq!(body["refused"], true);
    assert_eq!(body["unsaved"]["uncommitted"][0], " M src/lib.rs");
    assert_eq!(body["unsaved"]["unpushed"][0], "1a2b3c4 wip");
    let unread = replace_result(
        "RUS200",
        ReplaceAnswer::Refused {
            why: "unread".to_string(),
            unsaved: Some(work(&[], &[], false)),
        },
    );
    let text = format!(
        "{}{}",
        String::from_utf8_lossy(&unread.stdout),
        String::from_utf8_lossy(&unread.stderr)
    );
    assert!(text.contains("last sleep"), "{text}");
}

/// Two channels, each with a member; the replace tool, linked to the hub.
struct TwoChannels {
    fixture: Fixture,
    coordinator: AgentId,
    member: AgentId,
    other_coordinator: AgentId,
    stranger: AgentId,
    tool: CloudReplaceTool,
    sandbox: tempfile::TempDir,
}

fn channel(slug: &str) -> NewChannel {
    NewChannel {
        slug: slug.to_string(),
        title: slug.to_string(),
        ..NewChannel::default()
    }
}

async fn two_channels() -> TwoChannels {
    let fixture = fixture("unused");
    let site = create_channel(&fixture.hub, channel("site")).await.unwrap();
    let docs = create_channel(&fixture.hub, channel("docs")).await.unwrap();
    let member = add_agent(&fixture.hub, site.coordinator, "reviewer")
        .unwrap()
        .agent_id();
    let stranger = add_agent(&fixture.hub, docs.coordinator, "reviewer")
        .unwrap()
        .agent_id();
    let link = HubLink::default();
    link.set(&fixture.hub);
    TwoChannels {
        coordinator: site.coordinator,
        member,
        other_coordinator: docs.coordinator,
        stranger,
        tool: CloudReplaceTool::new(link),
        sandbox: tempfile::tempdir().unwrap(),
        fixture,
    }
}

fn hex(agent: AgentId) -> String {
    agent.to_hex()
}

async fn replace_as(world: &TwoChannels, caller: AgentId, target: AgentId) -> String {
    let mut ctx = ToolContext::new(
        Sandbox::new(world.sandbox.path()).unwrap(),
        ToolConfig::default(),
    );
    ctx.caller_agent_id = Some(caller);
    let args = json!({"agent": hex(target), "reason": "every claim is refused"});
    let result = world.tool.execute(&ctx, args).await.unwrap();
    assert!(!result.ok, "refused");
    format!(
        "{}{}",
        String::from_utf8_lossy(&result.stdout),
        String::from_utf8_lossy(&result.stderr)
    )
}

#[tokio::test]
async fn cloud_status_accepts_self_and_the_coordinators_code_without_allowing_self_replace() {
    let world = two_channels().await;
    let hub = &world.fixture.hub;
    let caller = world.coordinator;
    let code = lock(&hub.registry)
        .find(caller)
        .unwrap()
        .code
        .clone()
        .unwrap();
    let mut ctx = ToolContext::new(
        Sandbox::new(world.sandbox.path()).unwrap(),
        ToolConfig::default(),
    );
    ctx.caller_agent_id = Some(caller);
    let status = CloudStatusTool::new(world.tool.link.clone());
    let mut asks = hub.coordinated.machines.take_asks().unwrap();
    for target in ["self", code.as_str()] {
        assert!(world
            .tool
            .ask(&ctx, target, "test".into(), true)
            .await
            .is_err());
    }
    assert!(asks.try_recv().is_err());

    let member = world.member;
    let loop_side = tokio::spawn(async move {
        for expected in [caller, caller, member] {
            let Some(MachineAsk::Status { member, reply }) = asks.recv().await else {
                panic!("expected only a status query");
            };
            assert_eq!(member, expected);
            reply.send(Ok(json!({"machine":hex(member)}))).unwrap();
        }
    });
    for target in ["self", code.as_str()] {
        let result = status.execute(&ctx, json!({"agent":target})).await.unwrap();
        assert!(result.ok);
        let body: Value = serde_json::from_slice(&result.stdout).unwrap();
        assert_eq!(body["member"], code);
        assert_eq!(body["machine"], hex(caller));
    }
    let result = status
        .execute(&ctx, json!({"agent":hex(member)}))
        .await
        .unwrap();
    assert!(result.ok);
    loop_side.await.unwrap();
}

#[tokio::test]
async fn cloud_status_keeps_self_scoped_to_the_authenticated_caller() {
    let world = two_channels().await;
    let hub = &world.fixture.hub;
    let status = CloudStatusTool::new(world.tool.link.clone());
    let other = lock(&hub.registry)
        .find(world.other_coordinator)
        .unwrap()
        .code
        .clone()
        .unwrap();
    let mut ctx = ToolContext::new(
        Sandbox::new(world.sandbox.path()).unwrap(),
        ToolConfig::default(),
    );
    let mut asks = hub.coordinated.machines.take_asks().unwrap();
    for (caller, target) in [
        (None, "self".to_string()),
        (Some(world.member), "self".to_string()),
        (Some(world.coordinator), other),
        (Some(world.coordinator), hex(world.stranger)),
    ] {
        ctx.caller_agent_id = caller;
        let call = status.execute(&ctx, json!({"agent":target}));
        let result = tokio::time::timeout(Duration::from_secs(3), call)
            .await
            .unwrap()
            .unwrap();
        assert!(!result.ok);
    }
    assert!(
        asks.try_recv().is_err(),
        "no out-of-scope machine was queried"
    );
}

#[tokio::test]
async fn a_coordinator_acts_only_on_members_of_its_own_channel() {
    let world = two_channels().await;
    let mut asks = world.fixture.hub.coordinated.machines.take_asks().unwrap();

    let why = replace_as(&world, world.coordinator, world.stranger).await;
    assert!(
        why.contains("not a member of your channel") || why.contains("no member"),
        "{why}"
    );
    let why = replace_as(&world, world.coordinator, world.coordinator).await;
    assert!(
        why.contains("not a member of your channel") || why.contains("no member"),
        "{why}"
    );
    let why = replace_as(&world, world.member, world.member).await;
    assert!(why.contains("only a channel's coordinator"), "{why}");
    let why = replace_as(&world, world.other_coordinator, world.member).await;
    assert!(
        why.contains("not a member of your channel") || why.contains("no member"),
        "{why}"
    );
    assert!(asks.try_recv().is_err(), "no ask reached the loop");
}

#[tokio::test]
async fn a_busy_member_is_refused_before_the_loop_is_asked() {
    let world = two_channels().await;
    let mut asks = world.fixture.hub.coordinated.machines.take_asks().unwrap();
    lock(&world.fixture.hub.cloud_turns).insert(world.member);
    let why = replace_as(&world, world.coordinator, world.member).await;
    assert!(why.contains("is working"), "{why}");
    assert!(asks.try_recv().is_err(), "no ask reached the loop");
}

#[tokio::test]
async fn an_idle_member_of_its_channel_is_asked_of_the_loop() {
    let world = two_channels().await;
    let mut asks = world.fixture.hub.coordinated.machines.take_asks().unwrap();
    let hub = Arc::clone(&world.fixture.hub);
    let loop_side = tokio::spawn(async move {
        let Some(MachineAsk::Replace(ask)) = asks.recv().await else {
            panic!("a replace");
        };
        assert!(!ask.accept_loss);
        assert_eq!(ask.reason, "every claim is refused");
        let _ = ask.reply.send(ReplaceAnswer::refused("the loop says no"));
        drop(hub);
    });
    let why = replace_as(&world, world.coordinator, world.member).await;
    loop_side.await.unwrap();
    assert!(why.contains("the loop says no"), "{why}");
}

#[test]
fn the_tools_are_coordinator_tools() {
    for tool in definitions() {
        assert!(
            crate::agent_definitions::COORDINATOR_TOOLS.contains(&tool.name.as_str()),
            "{}",
            tool.name
        );
    }
}
