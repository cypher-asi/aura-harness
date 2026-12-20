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
fn a_long_turn_and_a_large_log_stay_within_the_caps() {
    let agent = AgentId::generate();
    let mut txs = vec![Transaction::user_prompt(agent, "fix the build")];
    for n in 0..200 {
        let step = format!(
            "step {n}: cargo test failed on a long line of output {}",
            "x".repeat(60)
        );
        txs.push(text(agent, TransactionType::AgentMsg, &step));
    }
    let entries: Vec<RecordEntry> = (1..)
        .zip(txs)
        .map(|(seq, tx)| RecordEntry::builder(seq, tx).build())
        .collect();
    let turn = turn_text(&entries, 1).unwrap();
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("aura.log");
    let id = "0123456789abcdef";
    let line = format!(
        "05:01 WARN agent={id} plan limit reached {}\n",
        "y".repeat(100)
    );
    std::fs::write(&path, line.repeat(10 * 1024 * 1024 / line.len())).unwrap();
    let tail = read::tail_of(&path, read::APP_LOG_BYTES).unwrap();
    assert!(tail.len() as u64 <= read::APP_LOG_BYTES);
    let app = app_lines(&tail, id, "RUS200");
    let machine = line.repeat(MACHINE_LINES);
    for (source, said) in [
        (Source::Turns, &turn),
        (Source::App, &app),
        (Source::Machine, &machine),
    ] {
        for max in [DEFAULT_CHARS, MAX_CHARS] {
            let body = answer("RUS200", source, said, max);
            let kept = body["text"].as_str().unwrap().chars().count();
            assert!(kept <= max, "{source:?}: {kept} > {max}");
            assert!(
                body["cut_chars"].as_u64().unwrap_or_default() > 0,
                "{source:?}"
            );
        }
    }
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

/// A writer the test reads back.
#[derive(Clone, Default)]
struct Captured(std::sync::Arc<std::sync::Mutex<Vec<u8>>>);

impl std::io::Write for Captured {
    fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
        self.0.lock().unwrap().extend_from_slice(bytes);
        Ok(bytes.len())
    }

    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

/// R8: every checkpoint and failed checkpoint is in the member's app log
/// with its commit ids, where `member_log source=app` finds it.
#[test]
fn checkpoint_audit_lines_name_the_member_and_its_commits_for_member_log() {
    use crate::event_loop::checkpoints::{audit, Why};
    use aura_exec_tools::git_tool::checkpoint::{FailKind, Failed, Saved};
    let captured = Captured::default();
    let writer = captured.clone();
    let subscriber = tracing_subscriber::fmt()
        .with_ansi(false)
        .with_writer(move || writer.clone())
        .finish();
    let member = AgentId::new([0xab; 32]);
    let saved = Saved {
        sha: "1234567890abcdef".into(),
        head: "fedcba0987654321".into(),
        branch: "aura/x-ab12".into(),
        ..Saved::default()
    };
    tracing::subscriber::with_default(subscriber, || {
        audit(member, Why::Commit, &Ok(saved));
        audit(
            member,
            Why::TurnEnd,
            &Err(Failed::new(FailKind::Auth, "denied")),
        );
    });
    let log = String::from_utf8(captured.0.lock().unwrap().clone()).unwrap();
    let id = member.to_hex();
    let found = app_lines(&log, &id[..8], "RUS1");
    assert!(found.starts_with("2 lines about RUS1"), "{found}");
    assert!(found.contains("sha=1234567890abcdef"), "{found}");
    assert!(found.contains("head=fedcba0987654321"), "{found}");
    assert!(found.contains("kind=\"auth\""), "{found}");
}

/// Everything `write` logs, as the app's log file holds it.
fn captured_log(write: impl FnOnce()) -> String {
    let captured = Captured::default();
    let writer = captured.clone();
    let subscriber = tracing_subscriber::fmt()
        .with_ansi(false)
        .with_writer(move || writer.clone())
        .finish();
    tracing::subscriber::with_default(subscriber, write);
    let bytes = captured.0.lock().unwrap().clone();
    String::from_utf8(bytes).unwrap()
}

/// Write one of each transition, restore and recovery line about
/// `member`, the recovery from `source`.
fn write_transition_lines(member: AgentId, source: AgentId) {
    use crate::event_loop::checkpoints::guard::{log, Blocked, Passed};
    use crate::event_loop::checkpoints::{restore, Transition};
    use crate::event_loop::coordinator_view::work::audit_recover;
    use aura_exec_tools::git_tool::checkpoint::{FailKind, Failed, Restore, RestoreState, Saved};
    let failed = Failed {
        branch: Some("aura/x-cd34".into()),
        head: Some("aaaa1111bbbb2222".into()),
        ahead: vec!["aaaa111 unpushed work".to_string()].into(),
        ..Failed::new(FailKind::Auth, "denied")
    };
    let blocked = Blocked {
        transition: Transition::Move,
        failed: failed.clone(),
    };
    log(member, Transition::Move, &Err(blocked));
    log(
        member,
        Transition::Destroy,
        &Ok(Passed::LossAccepted(failed.clone())),
    );
    let restored = Restore {
        sha: Some("cccc3333dddd4444".into()),
        head: Some("aaaa1111bbbb2222".into()),
        ..Restore::only(RestoreState::AlreadyThere, "already there")
    };
    restore::settle(member, &restored, 0);
    // An archive is never refused: it goes ahead and is logged.
    let unsaved = Failed {
        head: Some("9999aaaa8888bbbb".into()),
        ..failed
    };
    log(
        member,
        Transition::Archive,
        &Ok(Passed::LossAccepted(unsaved)),
    );
    let recovered = Saved {
        sha: "eeee5555ffff6666".into(),
        ..Saved::default()
    };
    audit_recover(source, member, "eeee5555", &Ok(recovered));
}

/// R8: a blocked transition, an accepted loss, a restore, an archive that
/// went ahead with work unsaved and a recovery each leave a line in the
/// member's app log naming its commits.
#[test]
fn transition_restore_and_recovery_audit_lines_are_in_the_members_log() {
    let member = AgentId::new([0xcd; 32]);
    let source = AgentId::new([0xef; 32]);
    let log = captured_log(|| write_transition_lines(member, source));
    let id = member.to_hex();
    let found = app_lines(&log, &id[..8], "RUS2");
    assert!(found.starts_with("6 lines about RUS2"), "{found}");
    for part in [
        "A transition was refused",
        "transition=\"move\"",
        "head=\"aaaa1111bbbb2222\"",
        "accept_loss: a transition goes ahead",
        "transition=\"machine destroy\"",
        "Restore of a member's checkpoint",
        "sha=\"cccc3333dddd4444\"",
        "transition=\"archive\"",
        "head=\"9999aaaa8888bbbb\"",
        "sha=eeee5555ffff6666",
        "why=\"recover\"",
        &format!("from={}", source.to_hex()),
    ] {
        assert!(found.contains(part), "{part}: {found}");
    }
}
