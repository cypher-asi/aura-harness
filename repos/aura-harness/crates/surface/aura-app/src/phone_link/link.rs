//! The link's task: publish the projection to aura-api and apply the
//! commands phones leave for this device.

use super::{lock, Shared};
use aura_ui::{UiCommand, UiEvent};
use aura_ui_relay::{Client, Command, RelayError};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use tokio::sync::mpsc::WeakSender;
use tracing::{debug, info, warn};
use uuid::Uuid;
use zeroize::Zeroizing;

/// How often the link publishes a change and looks for commands.
const TICK: Duration = Duration::from_secs(2);

/// Longest an unchanged state goes unpublished, so a phone can tell a
/// desktop that is on from one that went away.
const HEARTBEAT: Duration = Duration::from_secs(60);

/// How long a read of the zOS sign-in is used before it is read again
/// (sooner when aura-api refuses it).
const SIGN_IN_TTL: Duration = Duration::from_secs(300);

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

/// Publish and take commands every [`TICK`] until the session or the UI
/// ends, then forget this device.
pub(super) async fn run(link: Link) {
    let Some(origin) = aura_config::aura_api_env::aura_api_url() else {
        warn!("The phone link is off: AURA_API_URL is not set");
        return;
    };
    let client = match Client::new(&origin) {
        Ok(client) => client,
        Err(error) => {
            warn!(%error, "The phone link is off");
            return;
        }
    };
    let device = match device_id(&link.data_dir).await {
        Ok(device) => device,
        Err(error) => {
            warn!(%error, "The phone link is off: no device id");
            return;
        }
    };
    info!(origin = client.origin(), %device, "Phones can see and drive this app through aura-api");
    let name = tokio::task::spawn_blocking(device_name)
        .await
        .unwrap_or_else(|_| UNNAMED.to_string());
    let mut relay = Relay::new(client, device, name);
    while link.events.strong_count() > 0 && link.to_ui.strong_count() > 0 {
        relay.tick(&link).await;
        tokio::time::sleep(TICK).await;
    }
    relay.forget().await;
}

/// The relay as this device uses it.
struct Relay {
    client: Client,
    device: Uuid,
    name: String,
    /// The zOS access token, `None` when signed out, and when it was read
    token: Option<Zeroizing<String>>,
    token_read: Option<Instant>,
    /// Whether aura-api has this user's account
    signed_in: bool,
    /// The version last published, and when
    published: Option<(u64, Instant)>,
    /// The last failure reported, so a lasting one is logged once
    failing: Option<String>,
}

impl Relay {
    fn new(client: Client, device: Uuid, name: String) -> Self {
        Self {
            client,
            device,
            name,
            token: None,
            token_read: None,
            signed_in: false,
            published: None,
            failing: None,
        }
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
            RelayError::Unauthorized => self.token_read = None,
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

    /// The zOS access token, read again every [`SIGN_IN_TTL`] or after a
    /// refusal; `None` while signed out.
    async fn token(&mut self) -> Option<Zeroizing<String>> {
        let stale = self.token_read.is_none_or(|at| at.elapsed() > SIGN_IN_TTL);
        if stale {
            // The keyring may block.
            let read = tokio::task::spawn_blocking(|| {
                aura_auth::CredentialStore::load().map(|session| session.access_token)
            })
            .await
            .ok()
            .flatten();
            self.token = read.map(Zeroizing::new);
            self.token_read = Some(Instant::now());
        }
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
    let event = match command {
        Command::Send { channel, text } => {
            let Some(agent_id) = coordinator(link, &channel) else {
                return;
            };
            UiEvent::UserMessage {
                agent_id,
                text,
                shown: false,
                attachments: Vec::new(),
            }
        }
        Command::Approve { request } => answered(link, request, UiEvent::Approve).await,
        Command::Deny { request } => answered(link, request, UiEvent::Deny).await,
        Command::Stop { channel } => match coordinator(link, &channel) {
            Some(agent_id) => UiEvent::Cancel(agent_id),
            None => return,
        },
    };
    if let Some(events) = link.events.upgrade() {
        let _ = events.send(event).await;
    }
}

/// The coordinator of `channel`, or `None` (logged) when it isn't listed.
fn coordinator(link: &Link, channel: &str) -> Option<String> {
    let agent = lock(&link.projection)
        .coordinator_of(channel)
        .map(str::to_string);
    if agent.is_none() {
        warn!(%channel, "A phone named a channel this app doesn't list");
    }
    agent
}

/// The answer `answer` to approval `request`, after closing its card in
/// this app's UI, which only closes the cards it answered itself.
async fn answered(link: &Link, request: String, answer: fn(String) -> UiEvent) -> UiEvent {
    let owner = lock(&link.projection).close_approval(&request);
    if let (Some(agent_id), Some(to_ui)) = (owner, link.to_ui.upgrade()) {
        let close = UiCommand::ForAgent {
            agent_id,
            command: Box::new(UiCommand::CloseApproval(request.clone())),
        };
        let _ = to_ui.send(close).await;
    }
    answer(request)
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
