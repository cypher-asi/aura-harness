//! The link's task: while the switch is on, publish the projection to
//! aura-api and apply the commands phones leave for this device.

use super::{lock, Shared};
use aura_ui::{UiCommand, UiEvent};
use aura_ui_relay::{Client, Command, RelayError};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use tokio::sync::mpsc::WeakSender;
use tokio::sync::watch;
use tracing::{debug, info, warn};
use uuid::Uuid;
use zeroize::Zeroizing;

/// How often the link publishes a change and looks for commands.
const TICK: Duration = Duration::from_secs(2);

/// Longest an unchanged state goes unpublished, so a phone can tell a
/// desktop that is on from one that went away.
const HEARTBEAT: Duration = Duration::from_secs(60);

/// How close to its expiry the ZID access token is renewed before it is
/// sent.
const TOKEN_MARGIN_SECS: i64 = 120;

/// What phones call a device whose hostname can't be read.
const UNNAMED: &str = "AURA desktop";

/// The file in the data directory that names this device to the relay.
const DEVICE_FILE: &str = "phone-link-device";

/// What the link's task works with.
pub(super) struct Link {
    pub(super) projection: Shared,
    /// The session's events, held weakly so the link never keeps the
    /// session open
    pub(super) events: WeakSender<UiEvent>,
    /// The UI's commands, held weakly likewise
    pub(super) to_ui: WeakSender<UiCommand>,
    pub(super) data_dir: PathBuf,
}

/// While the switch is on, publish and take commands every [`TICK`];
/// when it turns off, forget this device until it is on again. Ends,
/// forgetting this device, when the session or the UI ends.
pub(super) async fn run(link: Link, mut switch: watch::Receiver<bool>) {
    let mut relay = None;
    while switched(&mut switch, true).await {
        if relay.is_none() {
            relay = Relay::open(&link.data_dir).await;
        }
        let ended = match relay.as_mut() {
            Some(relay) => relay.serve(&link, &mut switch).await == Served::Ended,
            // Tried again once switched off and on.
            None => !switched(&mut switch, false).await,
        };
        if ended {
            break;
        }
    }
}

/// Wait until the switch is `on`; `false` once it never will be, the
/// events tee holding it having ended.
async fn switched(switch: &mut watch::Receiver<bool>, on: bool) -> bool {
    switch.wait_for(|&now| now == on).await.is_ok()
}

/// Why [`Relay::serve`] stopped.
#[derive(Debug, PartialEq, Eq)]
enum Served {
    /// The user switched the link off
    Off,
    /// The session or the UI ended
    Ended,
}

/// The relay as this device uses it.
struct Relay {
    client: Client,
    /// The ZID sign-in, whose token every call carries
    auth: aura_auth::AuthManager,
    device: Uuid,
    name: String,
    /// The last ZID access token sent, `None` while signed out
    token: Option<Zeroizing<String>>,
    /// Whether aura-api has this user's account
    signed_in: bool,
    /// The version last published, and when
    published: Option<(u64, Instant)>,
    /// The last failure reported, so a lasting one is logged once
    failing: Option<String>,
}

impl Relay {
    /// The relay at aura-api's origin, as this device; `None` (logged)
    /// when it can't be reached that way.
    async fn open(data_dir: &Path) -> Option<Self> {
        let origin = aura_config::aura_api_env::aura_api_origin();
        let client = Client::new(&origin)
            .inspect_err(|error| warn!(%error, "The phone link is off"))
            .ok()?;
        let device = device_id(data_dir)
            .await
            .inspect_err(|error| warn!(%error, "The phone link is off: no device id"))
            .ok()?;
        let auth = aura_auth::AuthManager::new()
            .inspect_err(|error| warn!(%error, "The phone link is off: no sign-in state"))
            .ok()?;
        let name = tokio::task::spawn_blocking(device_name)
            .await
            .unwrap_or_else(|_| UNNAMED.to_string());
        Some(Self::new(client, auth, device, name))
    }

    fn new(client: Client, auth: aura_auth::AuthManager, device: Uuid, name: String) -> Self {
        Self {
            client,
            auth,
            device,
            name,
            token: None,
            signed_in: false,
            published: None,
            failing: None,
        }
    }

    /// Publish and take commands until the switch turns off or the link
    /// ends, then forget this device.
    async fn serve(&mut self, link: &Link, switch: &mut watch::Receiver<bool>) -> Served {
        info!(
            origin = self.client.origin(),
            device = %self.device,
            "Phones can see and drive this app through aura-api"
        );
        let served = loop {
            if link.events.strong_count() == 0 || link.to_ui.strong_count() == 0 {
                break Served::Ended;
            }
            self.tick(link).await;
            tokio::select! {
                () = tokio::time::sleep(TICK) => {}
                still = switched(switch, false) => {
                    break if still { Served::Off } else { Served::Ended };
                }
            }
        };
        self.forget().await;
        // Switched on again, it publishes at once.
        self.published = None;
        if served == Served::Off {
            info!("The phone link is off");
        }
        served
    }

    async fn tick(&mut self, link: &Link) {
        let Some(token) = self.token().await else {
            return;
        };
        match self.step(link, &token).await {
            Ok(()) => {
                if self.failing.take().is_some() {
                    info!("The phone link is back");
                }
            }
            Err(error) => self.failed(&error),
        }
    }

    async fn step(&mut self, link: &Link, token: &str) -> Result<(), RelayError> {
        if !self.signed_in {
            self.client.sign_in(token).await?;
            self.signed_in = true;
        }
        self.publish(link, token).await?;
        self.take_commands(link, token).await
    }

    async fn publish(&mut self, link: &Link, token: &str) -> Result<(), RelayError> {
        let version = lock(&link.projection).version();
        let fresh = self
            .published
            .is_some_and(|(at_version, at)| at_version == version && at.elapsed() < HEARTBEAT);
        if fresh {
            return Ok(());
        }
        let state = lock(&link.projection).state(&self.name, now_ms());
        self.client.publish(token, self.device, &state).await?;
        self.published = Some((version, Instant::now()));
        Ok(())
    }

    async fn take_commands(&self, link: &Link, token: &str) -> Result<(), RelayError> {
        for waiting in self.client.commands(token, self.device).await? {
            match waiting.command {
                Some(command) => apply(link, command).await,
                None => debug!(command = %waiting.command_id, "Skipped a command of a newer phone"),
            }
            self.client
                .take(token, self.device, waiting.command_id)
                .await?;
        }
        Ok(())
    }

    fn failed(&mut self, error: &RelayError) {
        match error {
            error if error.needs_sign_in() => self.signed_in = false,
            _ => {}
        }
        let message = error.to_string();
        if self.failing.as_deref() == Some(message.as_str()) {
            debug!(error = %message, "The phone link is still failing");
        } else {
            warn!(error = %message, "The phone link failed; retrying");
            self.failing = Some(message);
        }
    }

    /// The ZID access token, renewed when it is close to expiry; `None`
    /// while signed out, or while it can't be renewed.
    async fn token(&mut self) -> Option<Zeroizing<String>> {
        self.token = match self.auth.zid_access_token(TOKEN_MARGIN_SECS).await {
            Ok(token) => token,
            Err(error) => {
                debug!(%error, "The phone link has no ZID token");
                None
            }
        };
        self.token.clone()
    }

    /// Take this device off the relay, as far as aura-api answers in a
    /// few seconds.
    async fn forget(&self) {
        let Some(token) = &self.token else {
            return;
        };
        let forget = self.client.forget(token, self.device);
        match tokio::time::timeout(Duration::from_secs(5), forget).await {
            Ok(Ok(())) => debug!("The phone link forgot this device"),
            Ok(Err(error)) => debug!(%error, "The phone link could not forget this device"),
            Err(_) => debug!("The phone link gave up forgetting this device"),
        }
    }
}

/// Do what a phone asked, as the UI would have.
pub(super) async fn apply(link: &Link, command: Command) {
    let applied = lock(&link.projection).command(command);
    let Some(applied) = applied else {
        return;
    };
    if let (Some(close), Some(to_ui)) = (applied.close, link.to_ui.upgrade()) {
        let _ = to_ui.send(close).await;
    }
    if let Some(events) = link.events.upgrade() {
        let _ = events.send(applied.event).await;
    }
}

/// This device's id in `data_dir`, made on first use.
async fn device_id(data_dir: &Path) -> std::io::Result<Uuid> {
    let file = data_dir.join(DEVICE_FILE);
    if let Ok(text) = tokio::fs::read_to_string(&file).await {
        if let Ok(id) = Uuid::parse_str(text.trim()) {
            return Ok(id);
        }
    }
    let id = Uuid::new_v4();
    tokio::fs::write(&file, id.to_string()).await?;
    Ok(id)
}

/// What phones call this device: `AURA on <hostname>`. Blocking IO.
fn device_name() -> String {
    let from_file = |path: &str| std::fs::read_to_string(path).ok();
    let host = from_file("/proc/sys/kernel/hostname")
        .or_else(|| from_file("/etc/hostname"))
        .or_else(|| std::env::var("HOSTNAME").ok())
        .or_else(|| std::env::var("COMPUTERNAME").ok())
        .map(|name| name.trim().to_string())
        .filter(|name| !name.is_empty());
    host.map_or_else(|| UNNAMED.to_string(), |host| format!("AURA on {host}"))
}

fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |since| {
            u64::try_from(since.as_millis()).unwrap_or(u64::MAX)
        })
}
