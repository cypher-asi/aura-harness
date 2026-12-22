//! The load harness: the real event loop and the real terminal UI with N
//! simulated agents, timed.
//!
//! A channel's coordinator has N members, half on this computer and half
//! on cloud machines, and as many archived agents sit in the registry
//! as a long-lived data directory has. While it runs:
//!
//! * each local member is assigned work every [`cast::TURN_EVERY`], which its
//!   mock model answers, so turns start and end, reports go back to the
//!   coordinator as inbox mail, and the coordinator's turns post to the
//!   channel;
//! * each cloud member streams one long turn through the real cloud turn
//!   path: text every 20 ms, a tool step now and then ([`content`] says
//!   what else they send);
//! * the user switches agents every second, scrolls, and types into the
//!   input box, each key timed until a frame shows it;
//! * a probe goes to the loop every 50 ms, to time how long an event
//!   waits.
//!
//! The loop and the agents run below the UI in CPU priority, as in the
//! app. Run it with
//! `AURA_LOAD_AGENTS=10,50,200 cargo test --profile cloud-dev -p aura-app --lib -- load:: --ignored --nocapture`
//! (`AURA_LOAD_SECS` sets the measured span, 10 s by default;
//! `AURA_LOAD_CONTENT` and `AURA_LOAD_BURN` add the content and the
//! builds [`content`] describes; `AURA_LOAD_UNPACED=1` builds the lists
//! and saves the inbox after every event, as before the pacing, for
//! comparison). It prints a table per N and the process's resident
//! memory before and after, for the memory side to compare.
//!
//! With `AURA_LOAD_SUMMARY=<file>` each run also adds one line to that
//! file ([`summary`]); `scripts/load-runs.sh` runs builds against each
//! other that way, interleaved. `AURA_LOAD_UI_CPUS=0-3` keeps the UI on
//! those CPUs ([`cpus`]). The frame recorder ([`frames`]) says why the
//! slowest frames were slow; `AURA_LOAD_TRACE=<file>` writes every frame
//! to a CSV file and `AURA_LOAD_RECORD=0` turns it off.
//! `AURA_LOAD_MIN_FRAME_MS` sets the least time between frames (16 ms
//! in the app), and `AURA_LOAD_COMMANDS` how many kinds of the UI's
//! commands the report lists (12).

use super::*;
use crate::event_loop::inbox as owed;
use cast::{cast, Cast, Driver, User};
use content::Content;
use measure::{header, row, rss_mib, ByKind, Spread};
use std::fmt::Write as _;
use std::sync::atomic::{AtomicBool, Ordering};

mod budget;
mod cast;
mod channel_refresh;
mod content;
mod cpus;
mod frames;
// dhat profiles with `--features dhat-heap` alone. With both features,
// as `cargo test --all-features` (CI) turns them on, mimalloc wins and
// dhat stays off: dhat would be the allocator of the whole test binary,
// and a pseudo-terminal's child allocates between fork and exec
// (portable-pty's `close_random_fds`), so it spun forever on dhat's lock
// whenever another test held it, and the test hung in `spawn` (CI's
// `cargo test` hung for its whole 6 hours from 2026-12-06 on).
#[cfg(all(feature = "dhat-heap", not(feature = "load-mimalloc")))]
mod heap;
// dhat is built but unused with both features on.
#[cfg(all(feature = "dhat-heap", feature = "load-mimalloc"))]
use dhat as _;
// The `aura` binary's allocator, so resident memory reads as it would
// there: the system allocator keeps far more after freeing.
#[cfg(feature = "load-mimalloc")]
#[global_allocator]
static MIMALLOC: mimalloc::MiMalloc = mimalloc::MiMalloc;
mod measure;
mod screen;

/// The reach refresh shared by incoming assignments and the minute sweep.
/// Time only the batch, not building the disposable registry or checking it.
#[tokio::test]
#[ignore = "load measurement: run with --ignored --nocapture"]
async fn placed_reach_batch() {
    let (fixture, _commands) = fixture();
    let cast = cast(&fixture, 200).await;
    for _ in 0..5 {
        let started = std::time::Instant::now();
        let batch = owed::reach_of_each(&fixture.hub, cast.cloud.clone()).await;
        let elapsed = started.elapsed();
        assert_eq!(batch.len(), cast.cloud.len());
        let edges: usize = batch.iter().map(|(_, peers)| peers.len()).sum();
        eprintln!("100 placed, 200 members, 200 archived: {edges} edges in {elapsed:?}");
        for ((agent, peers), expected) in batch.iter().zip(&cast.cloud) {
            assert_eq!(agent, expected);
            assert_eq!(peers.len(), 200);
        }
    }
}
mod summary;

/// How long the run warms up before it measures.
const WARM_UP: Duration = Duration::from_secs(2);
/// Runtime workers, as many as the machines the budgets were set on.
const WORKERS: usize = 4;
/// One cloud member in this many sends large tool steps, with `tools`.
const LARGE_EVERY: usize = 10;

fn env_list(name: &str, default: &[usize]) -> Vec<usize> {
    std::env::var(name)
        .ok()
        .map(|v| v.split(',').filter_map(|n| n.trim().parse().ok()).collect())
        .filter(|v: &Vec<usize>| !v.is_empty())
        .unwrap_or_else(|| default.to_vec())
}

/// What one run measured.
struct Measured {
    n: usize,
    content: Content,
    /// Busy processes competing for the CPU
    burn: usize,
    loop_events: ByKind,
    waits: Vec<Duration>,
    ui: screen::UiStats,
    /// Agent loop events dropped on a full channel
    dropped: u64,
    rss: (Option<f64>, Option<f64>),
    /// What `RocksDB` held natively at the end
    native: aura_store_db::NativeMemory,
    span: Duration,
}

/// What the loop listens to, for `fixture`'s hub, `b` taking the UI's
/// events from `events`.
pub(super) fn loop_inbox(
    fixture: &Fixture,
    b: &mut super::fixture::Borrowed,
    events: mpsc::Receiver<UiEvent>,
    quit: &CancellationToken,
) -> Inbox {
    b.events = events;
    let done = std::mem::replace(&mut b.done, mpsc::channel(1).1);
    let (link_tx, link_rx) = mpsc::channel(4);
    Inbox {
        done_rx: done,
        process_completions: mpsc::channel(1).1,
        notice_rx: fixture.hub.take_notices(),
        mail_rx: fixture.hub.open_mail(),
        link_rx,
        link_tx,
        quit: quit.clone(),
    }
}

/// The clock of a run: warm up, measure for `span`, then stop it all.
/// Returns what the loop kept meanwhile.
async fn clock(
    hub: Arc<AgentHub>,
    (stop, measuring): (Arc<AtomicBool>, Arc<AtomicBool>),
    quit: CancellationToken,
    span: Duration,
) -> crate::event_loop::timing::Kept {
    tokio::time::sleep(WARM_UP).await;
    #[cfg(all(feature = "dhat-heap", not(feature = "load-mimalloc")))]
    heap::snapshot("warm-up");
    hub.loop_work.timings.enable();
    hub.loop_work.timings.take();
    measuring.store(true, Ordering::Relaxed);
    tokio::time::sleep(span).await;
    measuring.store(false, Ordering::Relaxed);
    #[cfg(all(feature = "dhat-heap", not(feature = "load-mimalloc")))]
    heap::snapshot("the end of the span");
    let kept = hub.loop_work.timings.take();
    stop.store(true, Ordering::Relaxed);
    quit.cancel();
    kept
}

/// Pace `hub`'s lists and saves as the app paces them, unless asked to
/// run as before the pacing (`AURA_LOAD_UNPACED`).
fn pace(hub: &AgentHub) {
    if std::env::var_os("AURA_LOAD_UNPACED").is_none() {
        let work = &hub.loop_work;
        work.lists.set_every(crate::event_loop::pacing::LIST_EVERY);
        work.saves.set_every(crate::event_loop::pacing::SAVE_EVERY);
    }
}

/// Start a streaming cloud turn for each of `cloud`, until `stop`.
async fn start_streams(
    state: &LoopState<'_>,
    cloud: &[AgentId],
    stop: &Arc<AtomicBool>,
    content: Content,
) {
    for (at, agent) in cloud.iter().enumerate() {
        let (tx, rx) = mpsc::channel(256);
        crate::event_loop::cloud::follow::stream_events(state, *agent, rx).await;
        let large = at % LARGE_EVERY == 0;
        tokio::spawn(content::stream(tx, Arc::clone(stop), content, large));
    }
}

fn by_kind(events: Vec<(&'static str, Duration)>) -> ByKind {
    let mut by_kind = ByKind::default();
    for (kind, took) in events {
        by_kind.add(kind, took);
    }
    by_kind
}

/// The runtime the app runs its agents on, its threads below the UI in
/// CPU priority, with [`WORKERS`] workers.
fn app_runtime() -> tokio::runtime::Runtime {
    let mut runtime = crate::threads::Budget::for_cores(WORKERS).runtime();
    runtime.on_thread_start(crate::priority::agent_thread_start());
    runtime.build().unwrap()
}

/// Run the app with `n` members sending `content` for `span` on
/// `runtime`, at the app's priorities: the UI on a thread of its own
/// above the loop and agents.
fn measure(
    runtime: &tokio::runtime::Runtime,
    n: usize,
    span: Duration,
    content: Content,
) -> Measured {
    let (start_ui, ui) = screen::spawn();
    let mut measured = std::thread::scope(|scope| {
        let looping = scope.spawn(|| {
            crate::priority::lower_this_thread(crate::priority::runtime_nice());
            runtime.block_on(run(n, span, content, start_ui))
        });
        looping.join().unwrap()
    });
    measured.ui = ui.join().unwrap();
    measured
}

/// The UI's side of a run, handed to the UI thread when the run starts.
struct UiSide {
    start: std::sync::mpsc::Sender<screen::UiStart>,
    commands: mpsc::Receiver<UiCommand>,
    events: mpsc::Sender<UiEvent>,
}

/// Run the app with `n` members for `span`, measuring after a warm-up;
/// the UI runs on the thread `start_ui` starts. What the UI measured is
/// left for the caller to take from that thread.
async fn run(
    n: usize,
    span: Duration,
    content: Content,
    start_ui: std::sync::mpsc::Sender<screen::UiStart>,
) -> Measured {
    let (rss_before, dropped_before) = (rss_mib(), aura_agent::dropped_events());
    let burn = content::Burn::start().await;
    let (fixture, commands) = fixture();
    let cast = cast(&fixture, n).await;
    if content.long {
        content::seed_long_chats(&fixture.store, &cast.local);
    }
    let (events_tx, events_rx) = mpsc::channel::<UiEvent>(100);
    let mut b = borrowed(&fixture);
    let quit = CancellationToken::new();
    let mut inbox = loop_inbox(&fixture, &mut b, events_rx, &quit);
    pace(&fixture.hub);
    let mut state = loop_state(&fixture, &mut b);
    owed::restore_saved(&mut state).await;
    let ui = UiSide {
        start: start_ui,
        commands,
        events: events_tx,
    };
    let hub = Arc::clone(&fixture.hub);
    let kept = drive(
        &mut state,
        &mut inbox,
        (hub, cast, content),
        ui,
        (quit, span),
    )
    .await;
    fixture.hub.cancel_all();
    Measured {
        n,
        content,
        burn: burn.count(),
        loop_events: by_kind(kept.events),
        waits: kept.waits,
        ui: screen::UiStats::default(),
        dropped: aura_agent::dropped_events() - dropped_before,
        rss: (rss_before, rss_mib()),
        native: fixture.store.native_memory(),
        span,
    }
}

/// Run the loop with `cast` sending `content`, the user and the UI,
/// until the clock stops it all after `span`. Returns what the loop kept.
async fn drive(
    state: &mut LoopState<'_>,
    inbox: &mut Inbox,
    (hub, cast, content): (Arc<AgentHub>, Cast, Content),
    ui: UiSide,
    (quit, span): (CancellationToken, Duration),
) -> crate::event_loop::timing::Kept {
    let stop = Arc::new(AtomicBool::new(false));
    let measuring = Arc::new(AtomicBool::new(false));
    start_streams(state, &cast.cloud, &stop, content).await;
    if content.mail {
        let members = cast.local.iter().map(|(agent, _)| *agent).collect();
        let mail = content::mail(
            Arc::clone(&hub),
            cast.coordinator,
            members,
            Arc::clone(&stop),
        );
        tokio::spawn(mail);
    }
    let _ = ui
        .events
        .send(UiEvent::OpenChannel(cast.channel.clone()))
        .await;
    let user = User {
        hub: Arc::clone(&hub),
        events: ui.events.clone(),
        everyone: cast.everyone(),
        stop: Arc::clone(&stop),
    };
    let started = ui.start.send(screen::UiStart {
        commands: ui.commands,
        events: ui.events,
        stop: Arc::clone(&stop),
        measuring: Arc::clone(&measuring),
        resize: content.resize,
        beside: Box::new(move || user.run()),
    });
    assert!(started.is_ok(), "the UI thread waits for its start");
    let driver = Driver {
        hub: Arc::clone(&hub),
        cast,
        stop: Arc::clone(&stop),
    };
    let mut started = startup::Startup::finished();
    let (_, (), kept) = tokio::join!(
        run::run_loop(state, inbox, &mut started),
        driver.run(),
        clock(hub, (stop, measuring), quit, span)
    );
    kept
}

/// `measured` as a table.
fn report(measured: &Measured) -> String {
    let mut out = String::new();
    let busy: Duration = measured.loop_events.0.values().flatten().sum();
    let _ = writeln!(
        out,
        "\n=== N = {} members over {:?} ({}, {} busy processes): event loop busy {:.0}% ===",
        measured.n,
        measured.span,
        measured.content.describe(),
        measured.burn,
        100.0 * busy.as_secs_f64() / measured.span.as_secs_f64()
    );
    header(
        &mut out,
        "event loop: how long a probe waited (latency), ms",
    );
    row(&mut out, "probe wait", &Spread::of(&measured.waits));
    header(&mut out, "event loop: time per event, by kind, ms");
    for (kind, spread) in measured.loop_events.spreads() {
        row(&mut out, kind, &spread);
    }
    ui_lines(&mut out, measured);
    memory_lines(&mut out, measured);
    out
}

/// The UI's lines of `measured`'s report: frames and keys, commands, and
/// what the frame recorder saw.
fn ui_lines(out: &mut String, measured: &Measured) {
    header(out, "ui: frames, and keys until a frame shows them, ms");
    row(out, "render", &Spread::of(&measured.ui.frames));
    row(out, "key to frame", &Spread::of(&measured.ui.keys));
    let over =
        |samples: &[Duration], ms| Spread::per_mille_over(samples, Duration::from_millis(ms));
    let _ = writeln!(
        out,
        "  per 1,000: frames over 8 ms {:.1}, over 16 ms {:.1}; keys over 16 ms {:.1}",
        over(&measured.ui.frames, 8),
        over(&measured.ui.frames, 16),
        over(&measured.ui.keys, 16)
    );
    let kinds = std::env::var("AURA_LOAD_COMMANDS").ok();
    let kinds = kinds.and_then(|kinds| kinds.parse().ok()).unwrap_or(12);
    header(
        out,
        &format!("ui: time per command, by kind (top {kinds}), ms"),
    );
    for (kind, spread) in measured.ui.commands.spreads().into_iter().take(kinds) {
        row(out, kind, &spread);
    }
    let mut sorted = measured.ui.depths.clone();
    sorted.sort_unstable();
    let p99 = sorted.get(sorted.len() * 99 / 100).copied().unwrap_or(0);
    let _ = writeln!(
        out,
        "ui: commands waiting p99 {p99}, max {}; longest UI stall {:.1} ms; agent events dropped {}",
        sorted.last().copied().unwrap_or(0),
        measured.ui.longest_gap.as_secs_f64() * 1000.0,
        measured.dropped
    );
    frames::report(out, &measured.ui.log);
}

/// The memory lines of `measured`'s report: resident, and what RocksDB
/// holds natively.
fn memory_lines(out: &mut String, measured: &Measured) {
    let _ = writeln!(
        *out,
        "memory: resident {:.0} MiB before, {:.0} MiB after",
        measured.rss.0.unwrap_or(0.0),
        measured.rss.1.unwrap_or(0.0)
    );
    let native = &measured.native;
    #[allow(clippy::cast_precision_loss)]
    let mib = |bytes: u64| bytes as f64 / (1024.0 * 1024.0);
    let _ = writeln!(
        *out,
        "memory: RocksDB native {:.1} MiB: block cache {:.1} (pinned {:.1}), memtables {:.1}, table readers {:.1}",
        mib(native.total()),
        mib(native.block_cache),
        mib(native.block_cache_pinned),
        mib(native.memtables),
        mib(native.table_readers)
    );
}

#[test]
#[ignore = "the load harness: run it with --ignored --nocapture"]
fn the_app_with_many_agents() {
    let span = Duration::from_secs(
        std::env::var("AURA_LOAD_SECS")
            .ok()
            .and_then(|s| s.parse().ok())
            .unwrap_or(10),
    );
    let runtime = app_runtime();
    for n in env_list("AURA_LOAD_AGENTS", &[10, 50, 200]) {
        #[cfg(all(feature = "dhat-heap", not(feature = "load-mimalloc")))]
        let _profiler = heap::profile(n);
        let measured = measure(&runtime, n, span, Content::from_env_or("prose"));
        println!("{}", report(&measured));
        summary::append(&measured);
    }
}
