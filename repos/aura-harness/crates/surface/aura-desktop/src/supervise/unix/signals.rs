//! The signals the supervisor hears while its child runs.

use rustix::process::Signal;
use tokio::signal::unix::{signal, SignalKind};

/// The stop signals the supervisor takes and passes on to its child:
/// SIGTERM and SIGINT (Ctrl+C). SIGHUP, a terminal closing, is not one.
pub(crate) struct Stops(pub(crate) Vec<(Signal, tokio::signal::unix::Signal)>);

impl Stops {
    fn new() -> Self {
        let kinds = [
            (Signal::TERM, SignalKind::terminate()),
            (Signal::INT, SignalKind::interrupt()),
        ];
        Self(
            kinds
                .into_iter()
                .filter_map(|(sig, kind)| Some((sig, signal(kind).ok()?)))
                .collect(),
        )
    }

    /// The next stop signal to come.
    pub(crate) async fn next(&mut self) -> Signal {
        if self.0.is_empty() {
            return std::future::pending().await;
        }
        let waits = self.0.iter_mut().map(|(sig, stream)| {
            Box::pin(async move {
                stream.recv().await;
                *sig
            })
        });
        futures::future::select_all(waits).await.0
    }
}

/// What the supervisor hears while its child runs: stop signals, and
/// the child ending (`SIGCHLD`; `None` when it can't be heard).
pub(crate) struct Watch {
    pub(crate) stops: Stops,
    pub(crate) exits: Option<tokio::signal::unix::Signal>,
    /// SIGHUP, taken so it doesn't end the supervisor, and never acted on:
    /// a terminal that closes leaves the supervisor and the app running.
    _hangups: Option<tokio::signal::unix::Signal>,
}

impl Watch {
    /// The supervisor's: stops, exits, and SIGHUP ignored. Called inside
    /// the runtime.
    pub(crate) fn new() -> Self {
        Self {
            stops: Stops::new(),
            exits: signal(SignalKind::child()).ok(),
            _hangups: signal(SignalKind::hangup()).ok(),
        }
    }

    /// Exits only, no stops: for tests, which must not take the test
    /// process's own signals.
    #[cfg(test)]
    pub(crate) fn exits_only() -> Self {
        Self {
            stops: Stops(Vec::new()),
            exits: signal(SignalKind::child()).ok(),
            _hangups: None,
        }
    }
}

/// A child of this process ended (or `exits` can't say: never).
pub(crate) async fn a_child_ended(exits: &mut Option<tokio::signal::unix::Signal>) {
    let ended = match exits {
        Some(exits) => exits.recv().await.is_some(),
        None => false,
    };
    if !ended {
        std::future::pending::<()>().await;
    }
}
