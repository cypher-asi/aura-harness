//! [`Worker`]: the network, on a thread of its own, so the app's frame is
//! never waiting on it. The app sends it [`Work`] and takes its
//! [`Update`]s each frame ([`Worker::updates`]).

use crate::zos::{self, Session};
use aura_ui_relay::{Client, Command, Device, RelayError};
use std::sync::mpsc;
use std::time::Duration;
use tokio::sync::mpsc as async_mpsc;
use uuid::Uuid;
use zeroize::Zeroizing;

/// How often the desktops are read while the app is in front.
const POLL: Duration = Duration::from_secs(2);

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
    SignInFailed(String),
    /// The sign-in ended, or aura-api stopped taking it
    SignedOut(Option<String>),
    Desktops(Vec<Device>),
    /// A command reached aura-api
    Sent,
    /// Something failed that the app should say
    Failed(String),
}

/// The network thread's two ends.
pub(crate) struct Worker {
    work: async_mpsc::UnboundedSender<Work>,
    updates: mpsc::Receiver<Update>,
}

impl Worker {
    /// A worker calling the aura-api at `origin`.
    pub(crate) fn start(origin: &str) -> Self {
        let (work, inbox) = async_mpsc::unbounded_channel();
        let (outbox, updates) = mpsc::channel();
        let client = Client::new(origin);
        let spawned = std::thread::Builder::new()
            .name("aura-mobile-network".to_string())
            .spawn(move || run(client, inbox, &outbox));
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

fn run(
    client: Result<Client, RelayError>,
    inbox: async_mpsc::UnboundedReceiver<Work>,
    outbox: &mpsc::Sender<Update>,
) {
    let client = match client {
        Ok(client) => client,
        Err(error) => {
            let _ = outbox.send(Update::Failed(error.to_string()));
            return;
        }
    };
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build();
    match runtime {
        Ok(runtime) => runtime.block_on(Network::new(client, outbox).serve(inbox)),
        Err(error) => {
            let _ = outbox.send(Update::Failed(format!("No network runtime: {error}")));
        }
    }
}

/// The worker's state on its thread.
struct Network<'a> {
    client: Client,
    outbox: &'a mpsc::Sender<Update>,
    session: Option<Session>,
    watching: bool,
}

impl<'a> Network<'a> {
    const fn new(client: Client, outbox: &'a mpsc::Sender<Update>) -> Self {
        Self {
            client,
            outbox,
            session: None,
            watching: true,
        }
    }

    async fn serve(mut self, mut inbox: async_mpsc::UnboundedReceiver<Work>) {
        let mut tick = tokio::time::interval(POLL);
        tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
        loop {
            tokio::select! {
                work = inbox.recv() => match work {
                    Some(work) => self.work(work).await,
                    None => return,
                },
                _ = tick.tick() => {
                    if self.watching {
                        self.refresh().await;
                    }
                }
            }
        }
    }

    fn say(&self, update: Update) {
        let _ = self.outbox.send(update);
    }

    async fn work(&mut self, work: Work) {
        match work {
            Work::SignIn { email, password } => match zos::sign_in(&email, &password).await {
                Ok(session) => self.start_session(session).await,
                Err(error) => self.say(Update::SignInFailed(error.to_string())),
            },
            Work::Restore(session) => self.start_session(session).await,
            Work::SignOut => {
                self.session = None;
                self.say(Update::SignedOut(None));
            }
            Work::Watch(on) => self.watching = on,
            Work::Refresh => self.refresh().await,
            Work::Send { device, command } => self.send(device, &command).await,
        }
    }

    /// Make sure aura-api has the account, then read the desktops.
    async fn start_session(&mut self, session: Session) {
        match self.client.sign_in(&session.token).await {
            Ok(()) => {
                self.session = Some(session.clone());
                self.say(Update::SignedIn(session));
                self.refresh().await;
            }
            Err(RelayError::Unauthorized) => {
                self.say(Update::SignInFailed("Sign in again.".to_string()));
            }
            Err(error) => self.say(Update::SignInFailed(error.to_string())),
        }
    }

    async fn refresh(&mut self) {
        let Some(session) = &self.session else {
            return;
        };
        match self.client.devices(&session.token).await {
            Ok(devices) => self.say(Update::Desktops(devices)),
            Err(error) => self.failed(&error),
        }
    }

    async fn send(&mut self, device: Uuid, command: &Command) {
        let Some(session) = &self.session else {
            return;
        };
        match self.client.send(&session.token, device, command).await {
            Ok(_) => self.say(Update::Sent),
            Err(error) => self.failed(&error),
        }
    }

    fn failed(&mut self, error: &RelayError) {
        if matches!(error, RelayError::Unauthorized) {
            self.session = None;
            let why = "Your sign-in ended. Sign in again.".to_string();
            self.say(Update::SignedOut(Some(why)));
        } else {
            self.say(Update::Failed(error.to_string()));
        }
    }
}
