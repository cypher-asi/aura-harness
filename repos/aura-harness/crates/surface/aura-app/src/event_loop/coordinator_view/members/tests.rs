//! What `manage_members` refuses before the loop sees it, and how its
//! answer stays a line per outcome.

use super::*;
use crate::event_loop::channels::{add_agent, create_channel};
use crate::event_loop::subagents::tests::fixture;
use aura_exec_tools::{Sandbox, ToolConfig};
use aura_store_db::NewChannel;

#[test]
fn the_two_new_definitions_stay_within_1300_chars_together() {
    let size: usize = [definition(), super::super::member_log::definition()]
        .iter()
        .map(|def| def.description.len() + def.input_schema.to_string().len())
        .sum();
    // 1 200 at first; `archive` saying what it does with unsaved work
    // took the rest.
    assert!(size <= 1_300, "{size} chars");
}

#[test]
fn move_actions_have_explicit_destinations() {
    let schema = definition().input_schema;
    let choices = schema["properties"]["action"]["enum"].as_array().unwrap();
    for (name, action) in [
        ("move_local", MemberAction::MoveLocal),
        ("move_cloud", MemberAction::MoveCloud),
    ] {
        assert!(choices.contains(&json!(name)));
        let parsed: Args =
            serde_json::from_value(json!({"action": name, "members": ["A"]})).unwrap();
        assert_eq!(parsed.action, action);
        assert_eq!(parsed.action.as_str(), name);
    }
    assert!(serde_json::from_value::<MemberAction>(json!("move")).is_err());
}

#[test]
fn members_with_one_outcome_share_a_line_and_what_was_done_comes_first() {
    let outcome = |name: &str, outcome: Result<&str, &str>| {
        let outcome = outcome.map(str::to_string).map_err(str::to_string);
        (name.to_string(), outcome)
    };
    let lines = grouped(&[
        outcome("RUS200", Err("it is working")),
        outcome("FEN6", Ok("archived")),
        outcome("RUS197", Ok("archived")),
        outcome("RUS207", Err("it is working")),
        outcome("EXP71", Err("work is queued for it")),
    ]);
    assert_eq!(
        lines,
        [
            "FEN6, RUS197: archived",
            "RUS200, RUS207: not done, it is working",
            "EXP71: not done, work is queued for it",
        ]
    );
}

fn args(action: MemberAction, members: &[&str], user_approved: bool) -> Args {
    Args {
        action,
        members: members.iter().map(|m| (*m).to_string()).collect(),
        reason: None,
        user_approved,
    }
}

/// Archiving is the coordinator's own call: nothing in the tool tells it
/// to go to the user for one, and a call that still passes the retired
/// `accept_loss` is read, not refused.
#[test]
fn archive_asks_for_no_approval_and_ignores_the_retired_accept_loss() {
    let tool = definition();
    assert!(tool.input_schema["properties"].get("accept_loss").is_none());
    assert!(!tool.description.contains("accept_loss"));
    let archive = tool.description.split("`unarchive`").next().unwrap();
    assert!(archive.contains("archives either way"), "{archive}");
    assert!(!archive.contains("user"), "{archive}");
    let old = json!({"action": "archive", "members": ["A"], "accept_loss": true});
    let parsed: Args = serde_json::from_value(old).unwrap();
    assert_eq!(parsed.action, MemberAction::Archive);
    assert_eq!(refusal(&parsed), None);
}

#[test]
fn zos_credits_need_the_users_approval_and_a_call_is_capped() {
    let zos = refusal(&args(MemberAction::FallbackZos, &["RUS200"], false));
    assert!(zos.is_some_and(|why| why.contains("user_approved")));
    assert_eq!(
        refusal(&args(MemberAction::FallbackZos, &["RUS200"], true)),
        None
    );
    let many: Vec<String> = (0..=MAX_MEMBERS).map(|n| format!("RUS{n}")).collect();
    let many: Vec<&str> = many.iter().map(String::as_str).collect();
    assert!(refusal(&args(MemberAction::Archive, &many, false)).is_some());
    assert!(refusal(&args(MemberAction::Archive, &[" ", ""], false)).is_some());
    assert_eq!(
        distinct(&["rus1".into(), "RUS1 ".into(), "x".into()]),
        ["rus1", "x"]
    );
}

fn channel(slug: &str) -> NewChannel {
    NewChannel {
        slug: slug.to_string(),
        title: slug.to_string(),
        ..NewChannel::default()
    }
}

async fn call(tool: &ManageMembersTool, caller: AgentId, args: Value) -> (bool, String) {
    let sandbox = tempfile::tempdir().unwrap();
    let mut ctx = ToolContext::new(Sandbox::new(sandbox.path()).unwrap(), ToolConfig::default());
    ctx.caller_agent_id = Some(caller);
    let result = tool.execute(&ctx, args).await.unwrap();
    let said = format!(
        "{}{}",
        String::from_utf8_lossy(&result.stdout),
        String::from_utf8_lossy(&result.stderr)
    );
    (result.ok, said)
}

#[tokio::test]
async fn a_move_rechecks_the_member_if_archived_after_lookup() {
    let fixture = fixture("unused");
    let by = create_channel(&fixture.hub, channel("site"))
        .await
        .unwrap()
        .coordinator;
    let member = add_agent(&fixture.hub, by, "reviewer").unwrap().agent_id();
    assert!(check_move_member(&fixture.hub, by, member).await.is_ok());
    crate::event_loop::subagents::lock(&fixture.hub.registry)
        .archive(member)
        .unwrap();
    assert!(check_move_member(&fixture.hub, by, member).await.is_err());
}

#[tokio::test]
async fn only_a_coordinator_acts_and_only_on_its_own_members() {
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
    let tool = ManageMembersTool::new(link);
    let archive = |member: AgentId| json!({"action": "archive", "members": [member.to_hex()]});

    let (ok, why) = call(&tool, member, archive(member)).await;
    assert!(!ok && why.contains(NOT_COORDINATOR), "{why}");
    let (ok, said) = call(&tool, site.coordinator, archive(stranger)).await;
    assert!(ok, "{said}");
    assert!(
        said.contains("not done, no member of your channel"),
        "{said}"
    );
    for action in ["move_local", "move_cloud"] {
        let args = json!({"action": action, "members": [stranger.to_hex()]});
        let (ok, said) = call(&tool, site.coordinator, args).await;
        assert!(
            ok && said.contains("not done, no member of your channel"),
            "{said}"
        );
    }
    let unarchive = json!({"action": "unarchive", "members": [member.to_hex()]});
    let (ok, said) = call(&tool, site.coordinator, unarchive).await;
    assert!(ok && said.contains("isn't archived"), "{said}");
    let zos = json!({"action": "fallback_zos", "members": [member.to_hex()]});
    let (ok, why) = call(&tool, site.coordinator, zos).await;
    assert!(!ok && why.contains("user_approved"), "{why}");
}
