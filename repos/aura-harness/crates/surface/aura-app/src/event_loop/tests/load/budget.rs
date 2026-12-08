//! The responsiveness the load harness holds the app to: a time budget
//! at 200 agents (ignored; release builds), and counts that every test
//! run checks: a burst of asks builds the agent lists and saves the
//! inbox once per interval, not once per ask; and seeding 200 agents
//! leaves at most the idle-session cap held.

use super::*;
use crate::event_loop::inbox as owed;

/// At 200 agents the loop takes an event within this, at p99 (it was
/// 15.6 ms before the pacing, 0.07 ms after).
const PROBE_WAIT_P99: Duration = Duration::from_millis(5);
/// At 200 agents the loop is busy at most this share of the time (68%
/// before the pacing, 15% after).
const LOOP_BUSY: f64 = 0.40;
/// At 200 agents no loop event takes longer than this.
const LONGEST_EVENT: Duration = Duration::from_millis(100);
/// At 200 agents a frame is drawn within this, at p99.
const FRAME_P99: Duration = Duration::from_millis(16);
/// At 200 agents a key shows on screen within this, at p99: a frame at
/// 60 Hz.
const KEY_P99: Duration = Duration::from_millis(16);
/// At 200 agents the UI never goes longer than this without looking for
/// input.
const LONGEST_STALL: Duration = Duration::from_millis(50);

/// With every kind of content at once, unless `AURA_LOAD_CONTENT` names
/// others.
#[test]
#[ignore = "a time budget: run it in release with --ignored"]
fn the_app_stays_responsive_with_200_agents() {
    let content = Content::from_env_or("all");
    let measured = measure(&app_runtime(), 200, Duration::from_secs(10), content);
    println!("{}", report(&measured));
    summary::append(&measured);
    let waits = Spread::of(&measured.waits);
    assert!(waits.count > 0, "probes reached the loop");
    assert!(
        waits.p99 <= PROBE_WAIT_P99,
        "probe wait p99 {:?}",
        waits.p99
    );
    let busy: Duration = measured.loop_events.0.values().flatten().sum();
    let share = busy.as_secs_f64() / measured.span.as_secs_f64();
    assert!(
        share <= LOOP_BUSY,
        "the loop was busy {:.0}%",
        share * 100.0
    );
    let longest = (measured.loop_events.spreads().iter())
        .map(|(kind, spread)| (spread.max, *kind))
        .max();
    if let Some((max, kind)) = longest {
        assert!(max <= LONGEST_EVENT, "{kind} took {max:?}");
    }
    let frames = Spread::of(&measured.ui.frames);
    assert!(frames.p99 <= FRAME_P99, "frame p99 {:?}", frames.p99);
    let keys = Spread::of(&measured.ui.keys);
    assert!(keys.p99 <= KEY_P99, "key to frame p99 {:?}", keys.p99);
    let stall = measured.ui.longest_gap;
    assert!(stall <= LONGEST_STALL, "the UI stalled for {stall:?}");
}

#[tokio::test]
async fn a_burst_of_list_asks_builds_the_lists_once_per_interval() {
    let (fixture, mut commands) = fixture();
    let hub = &fixture.hub;
    hub.loop_work.lists.set_every(Duration::from_secs(60));
    for _ in 0..100 {
        hub.send_agent_list().await;
    }
    let sent = drain(&mut commands)
        .into_iter()
        .filter(|(_, command)| matches!(command, UiCommand::SetAgents(_)))
        .count();
    assert_eq!(sent, 1, "once now; the rest wait for the interval");
    assert_eq!(hub.loop_work.lists.runs(), 1);
    assert!(
        !hub.loop_work.lists.take_due(),
        "due once the interval is over"
    );

    // What the user does goes at once.
    hub.loop_work.lists.set_urgent(true);
    hub.send_agent_list().await;
    hub.loop_work.lists.set_urgent(false);
    assert_eq!(hub.loop_work.lists.runs(), 2);
}

#[tokio::test]
async fn a_list_asked_for_within_the_interval_goes_from_the_loop_once_it_is_over() {
    let (fixture, mut commands) = fixture();
    fixture
        .hub
        .loop_work
        .lists
        .set_every(Duration::from_millis(30));
    let (events_tx, events_rx) = mpsc::channel::<UiEvent>(8);
    let mut b = borrowed(&fixture);
    let quit = CancellationToken::new();
    let mut inbox = loop_inbox(&fixture, &mut b, events_rx, &quit);
    let mut state = loop_state(&fixture, &mut b);
    fixture.hub.send_agent_list().await;
    fixture.hub.send_agent_list().await;
    drain(&mut commands);
    let hub = Arc::clone(&fixture.hub);
    let stop = async move {
        tokio::time::timeout(Duration::from_secs(5), async {
            while hub.loop_work.lists.runs() < 2 {
                tokio::time::sleep(Duration::from_millis(5)).await;
            }
        })
        .await
        .expect("the loop sends the lists it was asked for");
        quit.cancel();
        drop(events_tx);
    };
    let mut started = startup::Startup::finished();
    tokio::join!(run::run_loop(&mut state, &mut inbox, &mut started), stop);
    let sent = drain(&mut commands)
        .into_iter()
        .filter(|(_, command)| matches!(command, UiCommand::SetAgents(_)))
        .count();
    assert_eq!(sent, 1, "the last ask is not lost");
}

#[tokio::test]
async fn a_waiting_ui_event_goes_before_whatever_else_waits() {
    let (fixture, _commands) = fixture();
    let (events_tx, events_rx) = mpsc::channel::<UiEvent>(8);
    let mut b = borrowed(&fixture);
    let quit = CancellationToken::new();
    let mut inbox = loop_inbox(&fixture, &mut b, events_rx, &quit);
    let mut state = loop_state(&fixture, &mut b);
    fixture.hub.post_mail(aura_ui::events::MailView {
        id: crate::event_loop::mail::next_mail_id(),
        thread_id: "ui-first".to_string(),
        subject: "Report".to_string(),
        from_id: AgentId::generate().to_hex(),
        from_name: "Member".to_string(),
        to_id: state.active.to_hex(),
        to_name: "Coordinator".to_string(),
        reply: false,
        text: "Done.".to_string(),
        sent_ms: 1,
    });
    events_tx.send(UiEvent::ShowHelp).await.unwrap();
    quit.cancel();
    fixture.hub.loop_work.timings.enable();
    let mut started = startup::Startup::finished();
    run::run_loop(&mut state, &mut inbox, &mut started).await;
    let kept = fixture.hub.loop_work.timings.take();
    assert_eq!(
        kept.events.first().map(|(kind, _)| *kind),
        Some("ui event"),
        "the mail and the quit waited too"
    );
}

#[tokio::test]
async fn the_loop_saves_the_inbox_once_per_interval_however_many_events() {
    let (fixture, _commands) = fixture();
    let mut b = borrowed(&fixture);
    let mut state = loop_state(&fixture, &mut b);
    owed::restore_saved(&mut state).await;
    state.hub.loop_work.saves.set_every(Duration::from_secs(60));
    for _ in 0..100 {
        owed::save_paced(&state).await;
    }
    assert_eq!(
        state.hub.loop_work.saves.runs(),
        1,
        "one save, the rest due"
    );
    assert!(!state.hub.loop_work.saves.take_due());
}

#[tokio::test]
async fn opening_200_agents_holds_at_most_the_idle_session_cap() {
    use crate::event_loop::idle_sessions::{self, IDLE_SESSIONS_KEPT};
    let (fixture, _commands) = fixture();
    let agents: Vec<AgentId> = {
        let mut registry = subagents::lock(&fixture.hub.registry);
        (0..200)
            .map(|at| {
                registry
                    .create(Some(format!("Seeded {at}")))
                    .unwrap()
                    .agent_id()
            })
            .collect()
    };
    let mut b = borrowed(&fixture);
    let mut state = loop_state(&fixture, &mut b);
    for &agent in &agents {
        let registered = lock_registry_agent(&fixture, agent);
        let session = fixture
            .hub
            .factory
            .open(&registered, Vec::new(), None)
            .unwrap();
        state.idle.insert(agent, session);
        idle_sessions::left_idle(&mut state, agent).await;
    }
    // The cap, or one over it while the agent on screen is among the
    // oldest and can't be let go of.
    assert!(
        state.idle.len() <= IDLE_SESSIONS_KEPT + 1,
        "{}",
        state.idle.len()
    );
    assert!(state.idle.contains_key(&state.active));
}

/// Bytes a registry change (a title, an archive, a new agent) may
/// allocate with 200 agents registered: 318 KiB when each encoded every
/// agent, 37 KiB since it builds the changed row alone.
#[cfg(all(feature = "dhat-heap", not(feature = "load-mimalloc")))]
const REGISTRY_CHANGE_BYTES: u64 = 64 * 1024;

/// Run with `--features dhat-heap --lib -- --ignored registry_changes
/// --test-threads 1`; dhat counts the bytes, and is only the allocator
/// with that feature alone (not with `load-mimalloc`, so not under
/// `--all-features`). It counts every thread's bytes, so tests running
/// beside this one add theirs.
#[cfg(all(feature = "dhat-heap", not(feature = "load-mimalloc")))]
#[tokio::test]
#[ignore = "dhat counts every running test's bytes: run it alone, --ignored --test-threads 1"]
async fn registry_changes_allocate_little_with_200_agents() {
    let (fixture, _commands) = fixture();
    let mut registry = subagents::lock(&fixture.hub.registry);
    let agents: Vec<AgentId> = (0..200)
        .map(|at| {
            registry
                .create(Some(format!("Seeded {at}")))
                .unwrap()
                .agent_id()
        })
        .collect();
    let _profiler = dhat::Profiler::builder().testing().build();
    let before = dhat::HeapStats::get().total_bytes;
    let changes = 30;
    for at in 0..changes / 3 {
        registry.set_title(agents[at], "Parser escapes").unwrap();
        registry.archive(agents[100 + at]).unwrap();
        registry.create(Some(format!("Later {at}"))).unwrap();
    }
    let per_change = (dhat::HeapStats::get().total_bytes - before) / changes as u64;
    assert!(
        per_change < REGISTRY_CHANGE_BYTES,
        "a registry change allocated {per_change} bytes"
    );
}
