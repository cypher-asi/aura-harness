//! A device owns credentials and subscribes to one authoritative account.
use aura_auth_zos::ZosClient;
use aura_client::{transport::Endpoint, Command, Snapshot};
use std::sync::mpsc;
use tokio::sync::mpsc as queue;
use zeroize::Zeroizing;

pub enum Work {
    Connect(String),
    Disconnect,
    Login(String, Zeroizing<String>),
    Act(Command),
    Logout,
}

pub enum Update {
    Connected,
    SignedOut,
    State(Snapshot),
    Accepted(uuid::Uuid),
    Conflict(Command),
    Failed(uuid::Uuid, bool, String),
    Error(String),
}

pub struct Worker {
    pub send: queue::UnboundedSender<Work>,
    pub receive: mpsc::Receiver<Update>,
}

impl Worker {
    pub fn new() -> Self {
        let (send, rx) = queue::unbounded_channel();
        let (tx, receive) = mpsc::channel();
        std::thread::spawn(move || {
            let result = tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build();
            match result {
                Ok(rt) => rt.block_on(run(rx, &tx)),
                Err(e) => {
                    let _ = tx.send(Update::Error(e.to_string()));
                }
            }
        });
        Self { send, receive }
    }
}

struct Remote {
    endpoint: Endpoint,
    token: Option<Zeroizing<String>>,
    revision: Option<uuid::Uuid>,
}

impl Remote {
    fn new(origin: &str) -> anyhow::Result<Self> {
        let endpoint = Endpoint::new(origin)?;
        let token = credential(endpoint.origin())
            .and_then(|k| k.get_password().ok())
            .map(Zeroizing::new);
        Ok(Self {
            endpoint,
            token,
            revision: None,
        })
    }

    async fn refresh(&mut self) -> anyhow::Result<Option<Snapshot>> {
        let Some(token) = &self.token else {
            return std::future::pending().await;
        };
        let snapshot = self.endpoint.snapshot(token, self.revision).await?;
        if let Some(v) = &snapshot {
            self.revision = Some(v.revision);
        }
        Ok(snapshot)
    }
}

fn credential(origin: &str) -> Option<keyring::Entry> {
    keyring::Entry::new("aura.native.zos", origin).ok()
}

async fn run(mut rx: queue::UnboundedReceiver<Work>, tx: &mpsc::Sender<Update>) {
    let mut remote: Option<Remote> = None;
    let mut retry_at = tokio::time::Instant::now();
    loop {
        tokio::select! {
            biased;
            work = rx.recv() => {
                let Some(work) = work else { return; };
                let result = dispatch(work, &mut remote, tx).await;
                if let Err(e) = result { let _ = tx.send(Update::Error(e.to_string())); }
                retry_at = tokio::time::Instant::now();
            }
            result = async {
                tokio::time::sleep_until(retry_at).await;
                match &mut remote {
                    Some(r) => r.refresh().await,
                    None => std::future::pending().await,
                }
            } => match result {
                Ok(Some(s)) => { let _ = tx.send(Update::State(s)); }
                Ok(None) => {}
                Err(e) => {
                    if e.downcast_ref::<reqwest::Error>().and_then(reqwest::Error::status).is_some_and(|s| s.as_u16() == 401) {
                        if let Some(r) = &mut remote { clear(r); }
                        let _ = tx.send(Update::SignedOut);
                    }
                    let _ = tx.send(Update::Error(e.to_string()));
                    retry_at = tokio::time::Instant::now() + std::time::Duration::from_secs(3);
                }
            }
        }
    }
}

fn clear(r: &mut Remote) {
    if let Some(key) = credential(r.endpoint.origin()) {
        let _ = key.delete_credential();
    }
    r.token = None;
    r.revision = None;
}

async fn dispatch(
    work: Work,
    remote: &mut Option<Remote>,
    tx: &mpsc::Sender<Update>,
) -> anyhow::Result<()> {
    if matches!(work, Work::Disconnect) {
        *remote = None;
        return Ok(());
    }
    if let Work::Connect(origin) = &work {
        let r = Remote::new(origin)?;
        let authed = r.token.is_some();
        *remote = Some(r);
        let _ = tx.send(if authed {
            Update::Connected
        } else {
            Update::SignedOut
        });
        return Ok(());
    }
    let r = remote
        .as_mut()
        .ok_or_else(|| anyhow::anyhow!("Connect to your account service first"))?;
    match work {
        Work::Login(email, password) => {
            let session = ZosClient::new()?.login(&email, &password).await?;
            let token = Zeroizing::new(session.access_token.clone());
            let snapshot = r.endpoint.snapshot(&token, None).await?;
            if let Some(key) = credential(r.endpoint.origin()) {
                let _ = key.set_password(&token);
            }
            r.token = Some(token);
            let _ = tx.send(Update::Connected);
            if let Some(s) = snapshot {
                r.revision = Some(s.revision);
                let _ = tx.send(Update::State(s));
            }
        }
        Work::Logout => {
            let token = r.token.take();
            clear(r);
            let _ = tx.send(Update::SignedOut);
            if let Some(token) = token {
                ZosClient::new()?.logout(&token).await;
            }
        }
        Work::Act(cmd) => apply_command(r, cmd, tx).await?,
        Work::Connect(_) | Work::Disconnect => {}
    }
    Ok(())
}

async fn apply_command(
    r: &mut Remote,
    cmd: Command,
    tx: &mpsc::Sender<Update>,
) -> anyhow::Result<()> {
    let token = r
        .token
        .as_deref()
        .ok_or_else(|| anyhow::anyhow!("Sign in with ZOS"))?;
    if let Err(e) = r.endpoint.command(token, &cmd).await {
        let status = e
            .downcast_ref::<reqwest::Error>()
            .and_then(reqwest::Error::status);
        if status == Some(reqwest::StatusCode::CONFLICT) {
            if let Some(s) = r.endpoint.snapshot(token, None).await? {
                r.revision = Some(s.revision);
                let _ = tx.send(Update::State(s));
            }
            let _ = tx.send(Update::Conflict(cmd));
            return Ok(());
        }
        let retry = status
            .is_none_or(|s| s.is_server_error() || s == reqwest::StatusCode::TOO_MANY_REQUESTS);
        let _ = tx.send(Update::Failed(cmd.id, retry, e.to_string()));
        return Ok(());
    }
    let _ = tx.send(Update::Accepted(cmd.id));
    r.revision = None;
    Ok(())
}
