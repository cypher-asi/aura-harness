//! Quitting a session that has worked: how long `SessionTask::finish`
//! takes, then the runtime's teardown, with N agents that each ran K
//! turns this session (so each has an open run trace to close), and
//! optionally a foreground command still running at quit.
//!
//! Ignored by default:
//!
//! ```text
//! cargo test --release -p aura-app --test it shutdown_perf:: -- --ignored --nocapture
//! ```
//!
//! `AURA_PERF_AGENTS` lists the agent counts (default `1,10,40`),
//! `AURA_PERF_TURNS` the turns each agent runs (default `5`), and
//! `AURA_PERF_COMMAND=1` leaves a `sleep 60` running in the first
//! agent's terminal at quit. The process count after the quit says
//! whether that command outlived the session.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use aura_app::agent_registry::AgentRegistry;
use aura_app::session::{self, SessionOptions, SessionTask};
use aura_core_types::AgentId;
use aura_ui::{UiCommand, UiEvent};
use std::collections::HashMap;
use std::path::Path;
use std::time::{Duration, Instant};
use tokio::sync::mpsc;

fn env_list(name: &str, default: &[usize]) -> Vec<usize> {
    std::env::var(name).ok().map_or_else(
        || default.to_vec(),
        |v| v.split(',').filter_map(|n| n.trim().parse().ok()).collect(),
    )
}

/// A data dir in `dir` with `agents` agents; their ids.
fn seed(dir: &Path, agents: usize) -> Vec<AgentId> {
    let runtime = tokio::runtime::Runtime::new().unwrap();
    let db = aura_app::session_helpers::resolve_store_path(dir);
    let store = runtime
        .block_on(aura_app::local_store::open(dir, &db))
        .expect("store");
    let launch = std::env::current_dir().unwrap();
    let rows = aura_store_db::AgentStore::for_store(&store);
    let mut registry = AgentRegistry::open(rows, dir, &launch).expect("registry");
    let mut ids = vec![registry.active().agent_id()];
    while ids.len() < agents {
        ids.push(registry.create(None).expect("agent").agent_id());
    }
    ids
}

/// Wait until every agent in `waiting` has ended as many turns as it
/// is owed.
async fn wait_for_turns(
    commands: &mut mpsc::Receiver<UiCommand>,
    waiting: &mut HashMap<String, usize>,
) {
    while waiting.values().any(|left| *left > 0) {
        let command = tokio::time::timeout(Duration::from_secs(120), commands.recv())
            .await
            .expect("turns stalled")
            .expect("session ended");
        if let UiCommand::ForAgent { agent_id, command } = command {
            if let UiCommand::ShowError(problem) = command.as_ref() {
                eprintln!("turn of {agent_id} failed: {problem}");
            }
            if matches!(*command, UiCommand::Complete) {
                if let Some(left) = waiting.get_mut(&agent_id) {
                    *left = left.saturating_sub(1);
                }
            }
        }
    }
}

/// Start a session on `dir`, have every agent in `ids` run `turns`
/// turns, and leave a command running when `command` is set.
async fn work(
    dir: &Path,
    ids: &[AgentId],
    turns: usize,
    command: bool,
) -> (
    SessionTask,
    mpsc::Receiver<UiCommand>,
    mpsc::Sender<UiEvent>,
) {
    let options = SessionOptions {
        dir: Some(dir.to_path_buf()),
        provider: "mock".to_string(),
        ..SessionOptions::default()
    };
    let mut session = session::start(&options, None).await.expect("session");
    for turn in 0..turns {
        let mut waiting = HashMap::new();
        for id in ids {
            let agent_id = id.to_hex();
            session
                .events
                .send(UiEvent::UserMessage {
                    agent_id: agent_id.clone(),
                    text: format!("Pass {turn}: where does the time go?"),
                    shown: true,
                    attachments: Vec::new(),
                })
                .await
                .unwrap();
            waiting.insert(agent_id, 1);
        }
        wait_for_turns(&mut session.commands, &mut waiting).await;
    }
    if command {
        session
            .events
            .send(UiEvent::RunCommand {
                agent_id: ids[0].to_hex(),
                command: "bash -c 'sleep 60; true'".to_string(),
                cols: 80,
            })
            .await
            .unwrap();
        // Until it runs.
        let deadline = Instant::now() + Duration::from_secs(30);
        while sleeping() == 0 {
            assert!(Instant::now() < deadline, "the command never started");
            let _ = tokio::time::timeout(Duration::from_millis(50), session.commands.recv()).await;
        }
    }
    (session.task, session.commands, session.events)
}

/// How many `sleep 60` processes run on the machine.
fn sleeping() -> usize {
    std::process::Command::new("pgrep")
        .args(["-fx", "sleep 60"])
        .output()
        .map_or(0, |out| {
            String::from_utf8_lossy(&out.stdout).lines().count()
        })
}

fn ms(d: Duration) -> String {
    format!("{:>9.1}", d.as_secs_f64() * 1000.0)
}

#[test]
#[ignore = "load test; run with --ignored --nocapture"]
fn shutdown_after_work() {
    let key = tempfile::NamedTempFile::new().unwrap();
    std::env::set_var("AURA_STATE_KEY_FILE", key.path());
    std::fs::remove_file(key.path()).ok();
    let home = tempfile::tempdir().unwrap();
    // The run traces go to its `.aura` (`AuraHome::resolve`), not the
    // user's.
    std::env::set_var("HOME", home.path());
    // Not Gate, whose pick with no sign-in is a local model the mock
    // provider is never asked for.
    std::env::set_var("AURA_DEFAULT_MODEL", "claude-sonnet-4-5");
    let turns = env_list("AURA_PERF_TURNS", &[5])[0];
    let command = std::env::var_os("AURA_PERF_COMMAND").is_some();
    println!(
        "agents finish ms  teardown ms  total ms  left running   ({turns} turns each, command at quit: {command})"
    );
    for agents in env_list("AURA_PERF_AGENTS", &[1, 10, 40]) {
        let dir = tempfile::tempdir().unwrap();
        let ids = seed(dir.path(), agents);
        let runtime = aura_app::threads::Budget::of_machine()
            .runtime()
            .build()
            .unwrap();
        let (task, commands, events) = runtime.block_on(work(dir.path(), &ids, turns, command));
        // As a UI does once it closed: it no longer reads or sends.
        drop(commands);
        drop(events);
        let begin = Instant::now();
        let _ = runtime.block_on(task.finish());
        let finished = begin.elapsed();
        aura_app::threads::stop_runtime(runtime);
        let total = begin.elapsed();
        let left = sleeping();
        let runs =
            std::fs::read_dir(home.path().join(".aura").join("runs")).map_or(0, Iterator::count);
        println!(
            "{agents:>6} {} {}   {} {left:>12}   ({runs} run traces)",
            ms(finished),
            ms(total - finished),
            ms(total)
        );
        if left > 0 {
            let _ = std::process::Command::new("pkill")
                .args(["-fx", "sleep 60"])
                .status();
        }
    }
}
