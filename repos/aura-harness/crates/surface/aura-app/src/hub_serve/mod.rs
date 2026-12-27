//! The hub with no UI (`aura hub serve`, `docs/aura-in-the-cloud.md`
//! P4): today's session host (the agent host, channels, the mesh, the
//! cloud hub, workflows and schedules) running with no window or terminal
//! attached, as a service on an always-on machine, under systemd
//! (`aura_engine_cloud::hub_host`).
//!
//! ## Invariants
//!
//! - Every command the session sends a UI is drained at once, so agents
//!   never wait on a UI that isn't there ([`drain`]); with a door
//!   (`--listen`, [`door`]), each goes to the attached clients and the
//!   replay ring.
//! - It tells systemd it is ready once the session is open, and its
//!   freeze watchdog pings systemd only while the event loop moves
//!   (`app_log::watchdog::systemd`).
//! - `SIGTERM` or `SIGINT` ends it the way quitting the app does: running
//!   turns are cancelled and saved within the session's grace, under the
//!   same quit limit.

pub mod door;
mod zid_door;

use std::net::SocketAddr;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, OnceLock};

use anyhow::Context as _;
use aura_ui::UiCommand;
use tokio::sync::mpsc;
use tokio_util::sync::CancellationToken;
use tracing::info;

use crate::app_log::watchdog::{self, systemd};
use crate::session::{self, SessionOptions, UiSession};

pub use door::{Door, Doorman};
pub use zid_door::ZidDoorman;

/// What a serving hub has done, for its log and tests.
#[derive(Debug, Default)]
pub struct Served {
    /// UI commands the session sent
    pub drained: AtomicU64,
    /// Where its door listens, once bound
    pub bound: OnceLock<SocketAddr>,
}

/// Where clients attach (`--listen`), and who may.
pub struct Listen {
    /// The address to listen on; boxd's proxy puts TLS in front of it
    pub addr: SocketAddr,
    /// Who it lets in: the hub owner's ZID sign-in
    pub doorman: Arc<dyn Doorman>,
}

/// Serve the session `options` describe until `SIGTERM` or `SIGINT`.
///
/// # Errors
/// The session can't be opened, or its event loop ended with an error.
pub async fn serve(options: &SessionOptions, listen: Option<Listen>) -> anyhow::Result<()> {
    let quit = CancellationToken::new();
    let on_signal = quit.clone();
    tokio::spawn(async move {
        wait_for_signal().await;
        on_signal.cancel();
    });
    let served = Arc::new(Served::default());
    let stop = Stop {
        quit,
        limit: Some(crate::shutdown::QUIT_LIMIT),
    };
    serve_until(options, listen, stop, served).await
}

/// How a serving hub stops: when `quit` is cancelled, its stop held to
/// `limit` (the process is ended past it), when given.
pub struct Stop {
    /// Cancelled to stop
    pub quit: CancellationToken,
    /// Longest the stop may take
    pub limit: Option<std::time::Duration>,
}

/// Serve the session `options` describe, with a door at `listen` when
/// given, until `stop` says, counting what it does in `served`.
///
/// # Errors
/// As [`serve`], or the door's address can't be bound.
pub async fn serve_until(
    options: &SessionOptions,
    listen: Option<Listen>,
    stop: Stop,
    served: Arc<Served>,
) -> anyhow::Result<()> {
    let session = session::start(options, None)
        .await
        .context("opening the hub's session")?;
    let UiSession {
        events,
        commands,
        task,
        data_dir,
    } = session;
    info!(data = %data_dir.display(), mode = ?options.mode, "The hub serves with no UI");
    let door = match listen {
        Some(listen) => Some(open_door(listen, events.clone(), &stop.quit, &served).await?),
        None => None,
    };
    systemd::ready();
    let mut draining = tokio::spawn(drain(commands, Arc::clone(&served), door));
    // A failed loop drops its receiver. Stop serving immediately and collect
    // its real error via finish(), instead of waiting for a process signal.
    // Keep the drain alive through an intentional stop so final saves finish.
    let drained = tokio::select! {
        biased;
        () = stop.quit.cancelled() => Ok(()),
        () = events.closed() => Ok(()),
        result = &mut draining => result.context("the hub command drain failed"),
    };
    stop.quit.cancel();
    info!(
        drained = served.drained.load(Ordering::Relaxed),
        "The hub is stopping"
    );
    systemd::stopping();
    let _limit = stop.limit.map(|limit| {
        watchdog::quitting(false);
        crate::shutdown::QuitLimit::arm(limit)
    });
    drop(events);
    let finished = task.finish().await;
    draining.abort();
    finished.and(drained)
}

/// Bind the door at `listen`, serving until `quit`.
async fn open_door(
    listen: Listen,
    events: mpsc::Sender<aura_ui::UiEvent>,
    quit: &CancellationToken,
    served: &Served,
) -> anyhow::Result<Arc<Door>> {
    let door = Door::new(events, listen.doorman);
    let listener = tokio::net::TcpListener::bind(listen.addr)
        .await
        .with_context(|| format!("listening on {}", listen.addr))?;
    let bound = listener
        .local_addr()
        .context("reading the door's address")?;
    let _ = served.bound.set(bound);
    info!(%bound, "The hub's door is open");
    let router = door.router();
    let quit = quit.clone();
    tokio::spawn(async move {
        let served = axum::serve(listener, router).with_graceful_shutdown(quit.cancelled_owned());
        if let Err(error) = served.await {
            tracing::warn!(%error, "The hub's door closed");
        }
    });
    Ok(door)
}

/// Take every command the session sends, so none waits on a UI, and
/// give each to the door's clients when there is a door.
async fn drain(
    mut commands: mpsc::Receiver<UiCommand>,
    served: Arc<Served>,
    door: Option<Arc<Door>>,
) {
    while let Some(command) = commands.recv().await {
        served.drained.fetch_add(1, Ordering::Relaxed);
        if let Some(door) = &door {
            door.publish(command);
        }
    }
}

/// `SIGTERM` (systemd's stop) or `SIGINT`.
async fn wait_for_signal() {
    #[cfg(unix)]
    {
        use tokio::signal::unix::{signal, SignalKind};
        if let Ok(mut term) = signal(SignalKind::terminate()) {
            tokio::select! {
                _ = term.recv() => {}
                _ = tokio::signal::ctrl_c() => {}
            }
            return;
        }
    }
    let _ = tokio::signal::ctrl_c().await;
}
