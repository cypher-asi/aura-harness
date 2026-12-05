//! When the Files panel's root reaches the UI on a switch: ahead of the
//! slow reads of an agent not open yet, and how long after the select it
//! and the chat arrive (`files_root_timings`, a benchmark).

use super::*;
use aura_core_types::{RecordEntry, Transaction, TransactionType};
use aura_store_db::WriteStore;
use std::sync::Mutex;
use std::time::Instant;

/// Project agents a benchmark run switches to, each once.
const AGENTS: usize = 6;

/// A new agent of its own project in a fresh folder.
fn project_agent(fixture: &Fixture) -> (AgentId, TempDir) {
    let dir = TempDir::new().unwrap();
    let (agent, _) = subagents::lock(&fixture.hub.registry)
        .open_project(dir.path())
        .unwrap();
    (agent.agent_id(), dir)
}

/// Give `agent` a record of `turns` prompts and replies.
fn seed_turns(store: &RocksStore, agent: AgentId, turns: usize) {
    let mut prev: Option<Hash> = None;
    for turn in 0..turns {
        let seq = u64::try_from(turn * 2).unwrap_or(0) + 1;
        let prompt = PromptPayload::new(format!("Pass {turn}: what does the footer link to?"));
        let reply = format!("## Pass {turn}\n\nThe footer links to the changelog.").into_bytes();
        let entries = [
            (TransactionType::UserPrompt, prompt.to_bytes()),
            (TransactionType::AgentMsg, reply),
        ];
        for (at, (kind, payload)) in (0u64..).zip(entries) {
            let tx = Transaction::new_chained(agent, kind, payload, prev.as_ref());
            prev = Some(tx.hash);
            let entry = RecordEntry::builder(seq + at, tx).build();
            store.append_entry_direct(agent, entry.seq, &entry).unwrap();
        }
    }
}

/// Whether `command` points the Files panel at a root, for an agent or
/// for the screen.
fn is_root(command: &UiCommand) -> bool {
    match command {
        UiCommand::ForAgent { command, .. } => is_root(command),
        UiCommand::SetSandboxRoot(_) | UiCommand::SetSandboxRemote(_) => true,
        _ => false,
    }
}

fn is_chat(command: &UiCommand) -> bool {
    match command {
        UiCommand::ForAgent { command, .. } => is_chat(command),
        UiCommand::LoadConversation(_) => true,
        _ => false,
    }
}

#[tokio::test]
async fn an_agent_not_open_yet_gets_its_files_root_before_its_chat() {
    let (fixture, mut commands) = fixture();
    let mut b = borrowed(&fixture);
    let links = b.links.clone();
    let (agent, _dir) = project_agent(&fixture);
    let folder = subagents::lock(&fixture.hub.registry)
        .project_folder(agent)
        .unwrap();
    seed_turns(&fixture.store, agent, 3);
    let mut state = loop_state(&fixture, &mut b);

    handle_ui_event(&mut state, UiEvent::SelectAgent(agent.to_hex()), &links).await;
    let sent = drain(&mut commands);
    let at = |wanted: fn(&UiCommand) -> bool| sent.iter().position(|(_, c)| wanted(c));
    let root = at(is_root).expect("the root is sent");
    let chat = at(|c| matches!(c, UiCommand::LoadConversation(_))).expect("chat sent");
    assert!(root < chat, "the Files root comes ahead of the chat");
    let hex = agent.to_hex();
    assert!(
        matches!(&sent[root], (Some(to), UiCommand::SetSandboxRoot(r)) if *to == hex && *r == folder),
        "{:?}",
        sent[root]
    );
}

#[tokio::test]
async fn focusing_an_open_agent_sends_no_early_root() {
    let (fixture, mut commands) = fixture();
    let mut b = borrowed(&fixture);
    let links = b.links.clone();
    let (first, second) = (fixture.first, fixture.second);
    let mut state = loop_state(&fixture, &mut b);
    handle_ui_event(&mut state, UiEvent::SelectAgent(second.to_hex()), &links).await;
    settle(&mut state).await;
    let _ = drain(&mut commands);

    handle_ui_event(&mut state, UiEvent::FocusAgent(first.to_hex()), &links).await;
    let focused = drain(&mut commands);
    assert!(
        matches!(focused.first(), Some((None, UiCommand::SetActiveAgent(id))) if *id == first.to_hex()),
        "{focused:?}"
    );
}

/// When each kind of command arrived, after the select.
type Arrivals = Arc<Mutex<Vec<(Instant, bool, bool)>>>;

/// Take what the loop sends as the UI would, noting when each root and
/// chat arrives.
fn collect(mut commands: mpsc::Receiver<UiCommand>) -> Arrivals {
    let arrivals: Arrivals = Arc::default();
    let noted = Arc::clone(&arrivals);
    tokio::spawn(async move {
        while let Some(command) = commands.recv().await {
            let at = Instant::now();
            let (root, chat) = (is_root(&command), is_chat(&command));
            if root || chat {
                noted.lock().unwrap().push((at, root, chat));
            }
        }
    });
    arrivals
}

/// Milliseconds from `started` to the first arrival `kind` picks.
fn first_ms(arrivals: &[(Instant, bool, bool)], started: Instant, kind: usize) -> f64 {
    arrivals
        .iter()
        .find(|(_, root, chat)| if kind == 0 { *root } else { *chat })
        .map_or(f64::NAN, |(at, _, _)| {
            at.duration_since(started).as_secs_f64() * 1e3
        })
}

/// How many milliseconds after a select of a project agent not open yet,
/// with a long record (`AURA_FILES_TURNS`, 2,000 turns), its Files root
/// and its chat reach the UI:
/// `cargo test -p aura-app --lib -- files_root_timings --ignored --nocapture`.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[ignore = "benchmark"]
async fn files_root_timings() {
    let turns = std::env::var("AURA_FILES_TURNS")
        .ok()
        .and_then(|v| v.trim().parse().ok())
        .unwrap_or(2_000);
    let (fixture, commands) = fixture();
    let mut b = borrowed(&fixture);
    let links = b.links.clone();
    let made: Vec<(AgentId, TempDir)> = (0..AGENTS).map(|_| project_agent(&fixture)).collect();
    for (agent, _) in &made {
        seed_turns(&fixture.store, *agent, turns);
    }
    let mut state = loop_state(&fixture, &mut b);
    let arrivals = collect(commands);
    let (mut roots, mut chats) = (Vec::new(), Vec::new());
    for (agent, _) in &made {
        arrivals.lock().unwrap().clear();
        let started = Instant::now();
        handle_ui_event(&mut state, UiEvent::SelectAgent(agent.to_hex()), &links).await;
        settle(&mut state).await;
        // The collector takes what is still in the channel.
        tokio::time::sleep(Duration::from_millis(50)).await;
        let seen = arrivals.lock().unwrap().clone();
        roots.push(first_ms(&seen, started, 0));
        chats.push(first_ms(&seen, started, 1));
    }
    let median = |v: &mut Vec<f64>| {
        v.sort_by(f64::total_cmp);
        v[v.len() / 2]
    };
    println!("{AGENTS} project agents of {turns} turns, each selected once:");
    println!("  files root after select (ms): {roots:.1?}");
    println!("  chat after select (ms):       {chats:.1?}");
    println!(
        "  median: files root {:.1} ms, chat {:.1} ms",
        median(&mut roots),
        median(&mut chats)
    );
}
