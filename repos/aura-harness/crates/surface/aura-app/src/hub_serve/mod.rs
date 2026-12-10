//! The hub with no UI (`aura hub serve`, `docs/aura-in-the-cloud.md`
//! P4): today's session host (the agent host, channels, the mesh, the
//! cloud hub, workflows and schedules) running with no window or terminal
//! attached, as a service on an always-on machine, under systemd
//! (`aura_engine_cloud::hub_host`).
//!
//! ## Invariants
//!
//! - Every command the session sends a UI is drained at once, so agents
//!   never wait on a UI that isn't there ([`drain`]). What a client sees
//!   when it attaches (P5) is rebuilt from the session, not from these.
//! - It tells systemd it is ready once the session is open, and its
//!   freeze watchdog pings systemd only while the event loop moves
//!   (`app_log::watchdog::systemd`).
//! - `SIGTERM` or `SIGINT` ends it the way quitting the app does: running
//!   turns are cancelled and saved within the session's grace, under the
//!   same quit limit.

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;

use anyhow::Context as _;
use aura_ui::UiCommand;
use tokio::sync::mpsc;
use tokio_util::sync::CancellationToken;
use tracing::info;

use crate::app_log::watchdog::{self, systemd};
use crate::session::{self, SessionOptions, UiSession};

/// What a serving hub has done, for its log and tests.
#[derive(Debug, Default)]
pub struct Served {
    /// UI commands the session sent and nobody needed
    pub drained: AtomicU64,
}

/// Serve the session `options` describe until `SIGTERM` or `SIGINT`.
///
/// # Errors
/// The session can't be opened, or its event loop ended with an error.
pub async fn serve(options: &SessionOptions) -> anyhow::Result<()> {
    let quit = CancellationToken::new();
    let on_signal = quit.clone();
    tokio::spawn(async move {
        wait_for_signal().await;
        on_signal.cancel();
    });
    let served = Arc::new(Served::default());
    serve_until(options, quit, served, Some(crate::shutdown::QUIT_LIMIT)).await
}

/// Serve the session `options` describe until `quit` is cancelled,
/// counting what it drains in `served`; the stop is held to `limit`
/// (the process is ended past it), when given.
///
/// # Errors
/// As [`serve`].
pub async fn serve_until(
    options: &SessionOptions,
    quit: CancellationToken,
    served: Arc<Served>,
    limit: Option<std::time::Duration>,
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
    info!(data = %data_dir.display(), "The hub serves with no UI");
    systemd::ready();
    let draining = tokio::spawn(drain(commands, Arc::clone(&served)));
    quit.cancelled().await;
    info!(
        drained = served.drained.load(Ordering::Relaxed),
        "The hub is stopping"
    );
    systemd::stopping();
    let _limit = limit.map(|limit| {
        watchdog::quitting(false);
        crate::shutdown::QuitLimit::arm(limit)
    });
    drop(events);
    let finished = task.finish().await;
    draining.abort();
    finished
}

/// Take every command the session sends, so none waits on a UI.
async fn drain(mut commands: mpsc::Receiver<UiCommand>, served: Arc<Served>) {
    while commands.recv().await.is_some() {
        served.drained.fetch_add(1, Ordering::Relaxed);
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
