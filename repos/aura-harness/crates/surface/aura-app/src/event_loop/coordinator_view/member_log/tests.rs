//! Reading a member's turns and this app's log, keeping an answer small,
//! and whom a coordinator may read.

use super::read::{app_lines, turn_text};
use super::*;
use crate::event_loop::channels::{add_agent, create_channel};
use crate::event_loop::subagents::tests::fixture;
use aura_core_types::{RecordEntry, Transaction, TransactionType};
use aura_exec_tools::{Sandbox, ToolConfig};
use aura_store_db::NewChannel;

fn text(agent: AgentId, kind: TransactionType, text: &str) -> Transaction {
    Transaction::new_chained(agent, kind, text.as_bytes().to_vec(), None)
}

/// A record of three turns, each a prompt, a thought and a reply.
fn record() -> Vec<RecordEntry> {
    let agent = AgentId::generate();
    let mut txs = Vec::new();
    for turn in 1..=3 {
        txs.push(Transaction::user_prompt(agent, format!("task {turn}")));
        txs.push(text(agent, TransactionType::Reasoning, "thinking it over"));
        txs.push(text(
            agent,
            TransactionType::AgentMsg,
            &format!("reply {turn}"),
        ));
    }
    (1..)
        .zip(txs)
        .map(|(seq, tx)| RecordEntry::builder(seq, tx).build())
        .collect()
}

#[test]
fn a_turn_is_read_from_its_prompt_to_the_next_without_thinking() {
    let entries = record();
    let latest = turn_text(&entries, 1).unwrap();
    assert!(latest.starts_with("Turn 1 of 3 read: "), "{latest}");
    assert!(latest.contains("Prompt task 3"), "{latest}");
    assert!(latest.contains("Reply reply 3"), "{latest}");
    assert!(!latest.contains("task 2"), "{latest}");
    assert!(!latest.contains("thinking"), "{latest}");
    let oldest = turn_text(&entries, 3).unwrap();
    assert!(
        oldest.contains("task 1") && !oldest.contains("task 2"),
        "{oldest}"
    );
    assert_eq!(turn_text(&entries, 4), None);
    let begun = turn_text(&entries[1..3], 1).unwrap();
    assert!(begun.contains("started before what was read"), "{begun}");
    assert_eq!(turn_text(&[], 1), None);
}

#[test]
fn the_app_log_lines_naming_a_member_are_kept() {
    let id = "0123456789abcdef";
    let log = format!(
        "05:01 INFO turn started agent={id}0000\n05:02 INFO RUS2000 started\n\
         05:03 WARN RUS200: plan limit reached\n05:04 INFO another agent\n"
    );
    let found = app_lines(&log, id, "RUS200");
    assert!(found.starts_with("2 lines about RUS200"), "{found}");
    assert!(found.contains("turn started"), "{found}");
    assert!(found.contains("plan limit reached"), "{found}");
    assert!(!found.contains("RUS2000"), "{found}");
    assert!(!found.contains("another agent"), "{found}");
    assert!(app_lines("", id, "RUS200").starts_with("No lines"));
}

#[test]
fn an_answer_keeps_its_first_line_and_its_newest_part() {
    let mut long = String::from("Turn 1 of 1 read: 12:00:00 to 12:09:00, 400 entries");
    for n in 0..400 {
        long.push_str(&format!("\n12:0{}:00 ToolRes step {n} failed", n % 10));
    }
    let (cut, left_out) = newest(&long, DEFAULT_CHARS);
    assert!(
        cut.chars().count() <= DEFAULT_CHARS,
        "{}",
        cut.chars().count()
    );
    assert!(left_out > 0);
    assert!(cut.starts_with("Turn 1 of 1 read"), "{cut}");
    assert!(cut.ends_with("step 399 failed"), "{cut}");
    assert!(cut.contains("characters left out]"), "{cut}");
    let (max, _) = newest(&long, MAX_CHARS);
    assert!(max.chars().count() <= MAX_CHARS);
    assert_eq!(newest("short", DEFAULT_CHARS), ("short".to_string(), 0));
}

#[test]
fn an_answer_is_redacted_and_says_only_what_applies() {
    let secret = "token: sk-abcdefghijklmnop";
    let body = answer(
        "RUS200",
        Source::App,
        &format!("{secret} failed"),
        MAX_CHARS,
    );
    let said = body["text"].as_str().unwrap();
    assert!(!said.contains("abcdefghijklmnop"), "{said}");
    assert!(body["redacted"].as_u64().unwrap_or_default() >= 1, "{body}");
    assert!(body.get("cut_chars").is_none(), "{body}");
    let plain = answer("RUS200", Source::Turns, "all fine", MAX_CHARS);
    assert!(plain.get("redacted").is_none(), "{plain}");
    assert_eq!(plain["source"], "turns");
}

#[test]
fn the_definition_stays_small() {
    let def = definition();
    let size = def.description.len() + def.input_schema.to_string().len();
    assert!(size <= 1_200, "{size} chars");
}

fn channel(slug: &str) -> NewChannel {
    NewChannel {
        slug: slug.to_string(),
        title: slug.to_string(),
        ..NewChannel::default()
    }
}

async fn read_as(tool: &MemberLogTool, caller: AgentId, member: AgentId) -> (bool, String) {
    let sandbox = tempfile::tempdir().unwrap();
    let mut ctx = ToolContext::new(Sandbox::new(sandbox.path()).unwrap(), ToolConfig::default());
    ctx.caller_agent_id = Some(caller);
    let args = json!({"member": member.to_hex()});
    let result = tool.execute(&ctx, args).await.unwrap();
    let said = format!(
        "{}{}",
        String::from_utf8_lossy(&result.stdout),
        String::from_utf8_lossy(&result.stderr)
    );
    (result.ok, said)
}

#[tokio::test]
async fn only_a_coordinator_reads_and_only_its_own_members() {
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
    let tool = MemberLogTool::new(link);

    let (ok, why) = read_as(&tool, member, member).await;
    assert!(!ok && why.contains("only a channel's coordinator"), "{why}");
    let (ok, why) = read_as(&tool, site.coordinator, stranger).await;
    assert!(!ok && why.contains("member of your channel"), "{why}");
    let (ok, why) = read_as(&tool, site.coordinator, member).await;
    assert!(!ok && why.contains("holds no turn"), "a new member: {why}");
}
