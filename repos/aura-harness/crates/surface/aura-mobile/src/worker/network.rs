//! [`Network`]: the worker's state on its thread, and every call it makes
//! to zauth and aura-api.
//!
//! zauth's access tokens last 15 minutes. Before each relay call the
//! token is renewed when it expires within [`RENEW_MARGIN_SECS`], and once
//! more when aura-api refuses it anyway (a clock that's off). A renewal
//! zauth refuses ends the sign-in; one that can't reach zauth keeps the
//! session and uses its token while it lasts, as the desktop does.

use super::{Update, Work};
use crate::zid::{self, Session};
use aura_auth_zid::ZidIdentity;
use aura_core_auth::{AuthError, IdentityProvider};
use aura_ui_relay::{Client, Command, RelayError};
use chrono::Utc;
use std::sync::mpsc;
use std::time::Duration;
use tokio::sync::mpsc as async_mpsc;
use uuid::Uuid;
use zeroize::Zeroizing;

/// How often the desktops are read while the app is in front.
const POLL: Duration = Duration::from_secs(2);

/// Renew an access token with less than this left.
const RENEW_MARGIN_SECS: i64 = 60;

/// What the app says when aura-api refuses even a renewed token.
const REFUSED: &str = "aura-api refused your zID sign-in. Sign in again.";

/// Why a call with the session's token failed.
enum Trouble {
    /// The sign-in is over: zauth or aura-api refused it
    Ended(String),
    /// It failed this time; the session stays
    Failed(String),
}

/// The worker's state on its thread.
pub(super) struct Network<'a> {
    relay: Client,
    zid: ZidIdentity,
    outbox: &'a mpsc::Sender<Update>,
    session: Option<Session>,
    watching: bool,
}

impl<'a> Network<'a> {
    pub(super) const fn new(
        relay: Client,
        zid: ZidIdentity,
        outbox: &'a mpsc::Sender<Update>,
    ) -> Self {
        Self {
            relay,
            zid,
            outbox,
            session: None,
            watching: true,
        }
    }

    pub(super) async fn serve(mut self, mut inbox: async_mpsc::UnboundedReceiver<Work>) {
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
            Work::SignIn { email, password } => {
                match self.zid.client().login(&email, &password).await {
                    Ok(session) => self.start_session(Session::from(session)).await,
                    Err(error) => self.say(Update::SignInFailed(zid::sign_in_failure(&error))),
                }
            }
            Work::Restore(session) => self.start_session(session).await,
            Work::SignOut => self.sign_out().await,
            Work::Watch(on) => self.watching = on,
            Work::Refresh => self.refresh().await,
            Work::Send { device, command } => self.send(device, &command).await,
        }
    }

    /// Make sure aura-api has the account, then read the desktops.
    async fn start_session(&mut self, session: Session) {
        self.session = Some(session);
        match self
            .authorized(async |relay, token| relay.sign_in(token).await)
            .await
        {
            Ok(()) => {
                if let Some(session) = &self.session {
                    self.say(Update::SignedIn(session.clone()));
                }
                self.refresh().await;
            }
            Err(Trouble::Ended(why)) => {
                self.session = None;
                self.say(Update::SignedOut(Some(why)));
            }
            Err(Trouble::Failed(why)) => {
                self.session = None;
                self.say(Update::SignInFailed(why));
            }
        }
    }

    /// Show the sign-in screen at once, then end the session at zauth
    /// (best effort: an unreachable zauth lets it expire).
    async fn sign_out(&mut self) {
        let session = self.session.take();
        self.say(Update::SignedOut(None));
        if let Some(session) = session {
            self.zid.logout(session.zid()).await;
        }
    }

    async fn refresh(&mut self) {
        if self.session.is_none() {
            return;
        }
        match self
            .authorized(async |relay, token| relay.devices(token).await)
            .await
        {
            Ok(devices) => self.say(Update::Desktops(devices)),
            Err(trouble) => self.report(trouble),
        }
    }

    async fn send(&mut self, device: Uuid, command: &Command) {
        if self.session.is_none() {
            return;
        }
        let sent = self
            .authorized(async |relay, token| relay.send(token, device, command).await)
            .await;
        match sent {
            Ok(_) => self.say(Update::Sent),
            Err(trouble) => self.report(trouble),
        }
    }

    fn report(&mut self, trouble: Trouble) {
        match trouble {
            Trouble::Ended(why) => {
                self.session = None;
                self.say(Update::SignedOut(Some(why)));
            }
            Trouble::Failed(why) => self.say(Update::Failed(why)),
        }
    }

    /// `call` with the session's access token, renewed first when it is
    /// about to expire, and renewed and tried once more when aura-api
    /// refuses it.
    async fn authorized<T>(
        &mut self,
        call: impl AsyncFn(&Client, &str) -> Result<T, RelayError>,
    ) -> Result<T, Trouble> {
        let token = self.fresh_token(false).await?;
        match call(&self.relay, &token).await {
            Err(RelayError::Unauthorized) => {}
            done => return done.map_err(trouble),
        }
        let token = self.fresh_token(true).await?;
        call(&self.relay, &token).await.map_err(trouble)
    }

    /// The session's access token, renewed when it expires soon or when
    /// `force`d. Each renewal is said ([`Update::Renewed`]) so the app
    /// keeps the rotated refresh token.
    async fn fresh_token(&mut self, force: bool) -> Result<Zeroizing<String>, Trouble> {
        let Some(session) = self.session.clone() else {
            return Err(Trouble::Ended(zid::ENDED.to_string()));
        };
        let now = Utc::now();
        if !force && !session.zid().expires_within(now, RENEW_MARGIN_SECS) {
            return Ok(Zeroizing::new(session.token().to_string()));
        }
        match self.zid.client().refresh(session.zid()).await {
            Ok(fresh) => {
                let fresh = Session::from(fresh);
                let token = Zeroizing::new(fresh.token().to_string());
                self.say(Update::Renewed(fresh.clone()));
                self.session = Some(fresh);
                Ok(token)
            }
            Err(AuthError::ReauthRequired(_)) => Err(Trouble::Ended(zid::ENDED.to_string())),
            // zauth unreachable: the token still works until it expires.
            Err(_) if !force && session.zid().expires_at > now => {
                Ok(Zeroizing::new(session.token().to_string()))
            }
            Err(error) => Err(Trouble::Failed(error.to_string())),
        }
    }
}

/// What a relay failure means for the sign-in.
fn trouble(error: RelayError) -> Trouble {
    match error {
        RelayError::Unauthorized => Trouble::Ended(REFUSED.to_string()),
        other => Trouble::Failed(other.to_string()),
    }
}
