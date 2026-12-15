//! The one cached zauth token the gateway presents to zpay.

use std::fmt;
use std::sync::Arc;

use tokio::sync::Mutex;

use super::session::{login, refresh, Session};
use super::{
    err, ChallengeSigner, ZauthError, ZauthSignIn, MIN_REMAINING_SECS, RENEW_BEFORE_EXPIRY_SECS,
};

/// What [`ServiceToken::unconfigured`] answers instead of a token.
const NOT_CONFIGURED: &str = "the gateway's zauth sign-in for zpay is not configured: set \
                              ZAUTH_IDENTITY_ID, ZAUTH_MACHINE_ID and ZAUTH_MACHINE_KEY";

struct ZauthSource {
    http: reqwest::Client,
    sign_in: ZauthSignIn,
    signer: Arc<dyn ChallengeSigner>,
    /// One sign-in at a time; callers waiting on it reuse its token.
    session: Mutex<Option<Session>>,
}

enum Source {
    Zauth(Box<ZauthSource>),
    Fixed(String),
    Unconfigured,
}

/// The gateway's zauth service token for zpay. Cheap to clone; all clones
/// share one cached token. `Debug` never shows a token.
#[derive(Clone)]
pub struct ServiceToken {
    source: Arc<Source>,
}

impl fmt::Debug for ServiceToken {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self.source.as_ref() {
            Source::Zauth(zauth) => f
                .debug_struct("ServiceToken")
                .field("zauth", &zauth.sign_in.base_url)
                .field("machine_id", &zauth.sign_in.machine_id)
                .field("audience", &zauth.sign_in.audience)
                .finish_non_exhaustive(),
            Source::Fixed(_) => f.write_str("ServiceToken(fixed)"),
            Source::Unconfigured => f.write_str("ServiceToken(unconfigured)"),
        }
    }
}

impl ServiceToken {
    /// Sign in to zauth as `sign_in.machine_id`, signing with `signer`.
    pub fn zauth(
        http: reqwest::Client,
        sign_in: ZauthSignIn,
        signer: Arc<dyn ChallengeSigner>,
    ) -> Self {
        Self::from_source(Source::Zauth(Box::new(ZauthSource {
            http,
            sign_in,
            signer,
            session: Mutex::new(None),
        })))
    }

    /// No sign-in configured: every [`token`](Self::token) call fails, so
    /// paid requests answer billing unavailable while the rest of the
    /// gateway runs.
    pub fn unconfigured() -> Self {
        Self::from_source(Source::Unconfigured)
    }

    /// Whether a zauth sign-in is configured.
    pub fn is_configured(&self) -> bool {
        !matches!(self.source.as_ref(), Source::Unconfigured)
    }

    /// A fixed token, for tests against a stub zpay only; no setting
    /// selects it.
    #[doc(hidden)]
    pub fn fixed_for_tests(token: impl Into<String>) -> Self {
        Self::from_source(Source::Fixed(token.into()))
    }

    fn from_source(source: Source) -> Self {
        Self {
            source: Arc::new(source),
        }
    }

    /// A token with more than 60 s left: the cached one, a refreshed one
    /// or one from a new challenge sign-in. While zauth is failing, a
    /// cached token with more than 30 s left is still handed out.
    pub async fn token(&self) -> Result<String, ZauthError> {
        let zauth = match self.source.as_ref() {
            Source::Zauth(zauth) => zauth,
            Source::Fixed(token) => return Ok(token.clone()),
            Source::Unconfigured => return Err(err(NOT_CONFIGURED)),
        };
        let mut cached = zauth.session.lock().await;
        if let Some(current) = cached.as_ref() {
            if current.seconds_left() > RENEW_BEFORE_EXPIRY_SECS {
                return Ok(current.access_token.clone());
            }
        }
        match zauth.renew(cached.as_ref()).await {
            Ok(session) => {
                let token = session.access_token.clone();
                *cached = Some(session);
                Ok(token)
            }
            Err(e) => match cached.as_ref() {
                Some(current) if current.seconds_left() > MIN_REMAINING_SECS => {
                    tracing::warn!(
                        error = %e,
                        seconds_left = current.seconds_left(),
                        "zauth renewal failed; using the cached token until it nears expiry"
                    );
                    Ok(current.access_token.clone())
                }
                _ => {
                    *cached = None;
                    Err(e)
                }
            },
        }
    }

    /// Drop `token` after zpay refused it with 401, so the next
    /// [`token`](Self::token) signs in again. A token another caller
    /// already replaced is left alone.
    pub async fn invalidate(&self, token: &str) {
        if let Source::Zauth(zauth) = self.source.as_ref() {
            let mut cached = zauth.session.lock().await;
            if cached.as_ref().is_some_and(|s| s.access_token == token) {
                *cached = None;
            }
        }
    }
}

impl ZauthSource {
    /// A new session: `current`'s refreshed, else a new challenge sign-in.
    async fn renew(&self, current: Option<&Session>) -> Result<Session, ZauthError> {
        if let Some((refresh_token, session_id)) = current.and_then(Session::refresh_handle) {
            match refresh(&self.http, &self.sign_in, refresh_token, session_id).await {
                Ok(session) => return Ok(session),
                Err(e) => tracing::warn!(
                    error = %e,
                    "zauth token refresh failed; signing in again with the machine key"
                ),
            }
        }
        login(&self.http, &self.sign_in, self.signer.as_ref()).await
    }
}
