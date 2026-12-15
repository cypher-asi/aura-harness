//! [`Worker`]: the network, on a thread of its own, so the app's frame is
//! never waiting on it. The app sends it [`Work`] and takes its
//! [`Update`]s each frame ([`Worker::updates`]).

mod network;

use crate::zid::Session;
use aura_auth_zid::{ZidClient, ZidIdentity};
use aura_ui_relay::{Client, Command, Device};
use network::Network;
use std::sync::mpsc;
use tokio::sync::mpsc as async_mpsc;
use uuid::Uuid;
use zeroize::Zeroizing;

/// What the app asks of the network.
pub(crate) enum Work {
    SignIn {
        email: String,
        password: Zeroizing<String>,
    },
    /// A sign-in kept from an earlier run
    Restore(Session),
    SignOut,
    /// Whether the app is in front, so worth polling for
    Watch(bool),
    /// Read the desktops now
    Refresh,
    Send {
        device: Uuid,
        command: Command,
    },
}

/// What the network did.
#[derive(Debug)]
pub(crate) enum Update {
    SignedIn(Session),
    /// The session's tokens were renewed: keep it, since zauth's refresh
    /// tokens rotate and the old one is spent
    Renewed(Session),
    SignInFailed(String),
    /// The sign-in ended, or aura-api stopped taking it
    SignedOut(Option<String>),
    Desktops(Vec<Device>),
    /// A command reached aura-api
    Sent,
    /// Something failed that the app should say
    Failed(String),
}

/// Where the network goes: aura-api's origin and zauth's.
pub(crate) struct Origins<'a> {
    pub(crate) api: &'a str,
    pub(crate) zauth: &'a str,
}

/// The network thread's two ends.
pub(crate) struct Worker {
    work: async_mpsc::UnboundedSender<Work>,
    updates: mpsc::Receiver<Update>,
}

impl Worker {
    /// A worker calling aura-api and zauth at `origins`.
    pub(crate) fn start(origins: &Origins<'_>) -> Self {
        let (work, inbox) = async_mpsc::unbounded_channel();
        let (outbox, updates) = mpsc::channel();
        let clients = clients(origins);
        let spawned = std::thread::Builder::new()
            .name("aura-mobile-network".to_string())
            .spawn(move || run(clients, inbox, &outbox));
        if let Err(error) = spawned {
            // The app shows it; nothing else can be done without a thread.
            let (failed, updates) = mpsc::channel();
            let _ = failed.send(Update::Failed(format!("No network thread: {error}")));
            return Self { work, updates };
        }
        Self { work, updates }
    }

    pub(crate) fn send(&self, work: Work) {
        // A closed worker already said why, as its last update.
        let _ = self.work.send(work);
    }

    /// Every update since the last call.
    pub(crate) fn updates(&self) -> Vec<Update> {
        self.updates.try_iter().collect()
    }
}

/// The relay's client and zauth's, or why one can't be made.
fn clients(origins: &Origins<'_>) -> Result<(Client, ZidIdentity), String> {
    let relay = Client::new(origins.api).map_err(|error| error.to_string())?;
    let zid = ZidClient::with_origin(origins.zauth).map_err(|error| error.to_string())?;
    Ok((relay, ZidIdentity::with_client(zid)))
}

fn run(
    clients: Result<(Client, ZidIdentity), String>,
    inbox: async_mpsc::UnboundedReceiver<Work>,
    outbox: &mpsc::Sender<Update>,
) {
    let (relay, zid) = match clients {
        Ok(clients) => clients,
        Err(error) => {
            let _ = outbox.send(Update::Failed(error));
            return;
        }
    };
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build();
    match runtime {
        Ok(runtime) => runtime.block_on(Network::new(relay, zid, outbox).serve(inbox)),
        Err(error) => {
            let _ = outbox.send(Update::Failed(format!("No network runtime: {error}")));
        }
    }
}
