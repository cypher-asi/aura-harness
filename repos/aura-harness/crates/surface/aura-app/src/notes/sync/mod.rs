//! Notes' sync with aura-api, on a thread of its own so a pass (up to
//! 60 s per request) never holds up the editor.
//!
//! The worker holds where to get the signed-in user's token
//! ([`super::NotesSignIn`], asked before every pass), the roots that sync
//! and when each one's next pass is due
//! (`aura_store_notes::sync::schedule`). It writes notes straight to
//! disk; the service's watcher sees those writes like any outside
//! change and merges them into open notes. It reports each root's state
//! to the UI as `NotesUpdate::Sync`, and tells the service through its
//! inbox when a root is linked to a library or its library is gone.
//!
//! The token is never logged.

mod link;
mod worker;

use super::Input;
use aura_store_notes::Root;
use aura_ui::UiCommand;
use std::path::PathBuf;
use std::sync::mpsc;
use tokio::sync::mpsc as tokio_mpsc;

/// A root that syncs, and its library.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Linked {
    pub(crate) root: Root,
    pub(crate) library: String,
    pub(crate) name: String,
}

/// What the worker is told.
pub(crate) enum SyncInput {
    /// Where the token comes from now; the sign-in may have changed
    SignIn(std::sync::Arc<dyn super::NotesSignIn>),
    /// The roots that sync now
    Roots(Vec<Linked>),
    /// Find or make the library called `name` for `root`
    Link {
        root: Root,
        name: String,
    },
    /// A note was saved: pass soon
    Saved,
    /// The user is in Notes: poll as focused
    Touched,
    /// Notes came to the front: show every root's state again
    Show,
    Stop,
}

/// What the worker tells the service.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum SyncEvent {
    /// `root` is linked to the library `library`, called `name`
    Linked {
        root: aura_core_notes::RootId,
        library: String,
        name: String,
    },
    /// `root`'s library is gone from aura-api
    Gone(aura_core_notes::RootId),
}

/// What the worker starts from.
pub(crate) struct WorkerSetup {
    /// Where each root's sync state is kept
    pub(crate) state_dir: PathBuf,
    /// The Notes trash, where files the cloud deleted go
    pub(crate) trash_dir: PathBuf,
    /// This device's name, for conflict copies
    pub(crate) device_name: String,
    /// aura-api's origin
    pub(crate) api_origin: String,
    pub(crate) commands: tokio_mpsc::Sender<UiCommand>,
    pub(crate) inbox: mpsc::Sender<Input>,
}

/// The way to the worker. Dropping it stops the worker after its pass;
/// nobody waits for that pass.
pub(crate) struct SyncHandle {
    tx: mpsc::Sender<SyncInput>,
}

impl SyncHandle {
    /// Start the worker.
    pub(crate) fn start(setup: WorkerSetup) -> std::io::Result<Self> {
        let (tx, rx) = mpsc::channel();
        std::thread::Builder::new()
            .name("notes-sync".into())
            .spawn(move || worker::run(setup, &rx))?;
        Ok(Self { tx })
    }

    pub(crate) fn send(&self, input: SyncInput) {
        // A closed channel means the worker ended; nothing to tell.
        let _ = self.tx.send(input);
    }
}

impl Drop for SyncHandle {
    fn drop(&mut self) {
        let _ = self.tx.send(SyncInput::Stop);
    }
}

/// This device's name for conflict copies: its hostname.
pub(crate) fn device_name() -> String {
    let from_file = |path: &str| std::fs::read_to_string(path).ok();
    from_file("/proc/sys/kernel/hostname")
        .or_else(|| from_file("/etc/hostname"))
        .or_else(|| std::env::var("HOSTNAME").ok())
        .or_else(|| std::env::var("COMPUTERNAME").ok())
        .map(|name| name.trim().to_owned())
        .filter(|name| !name.is_empty())
        .unwrap_or_else(|| "aura".to_owned())
}
