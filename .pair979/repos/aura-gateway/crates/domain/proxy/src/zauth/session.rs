//! zauth's sign-in and refresh calls, and what the gateway reads of the
//! token they return.

use std::time::Duration;

use base64::Engine;
use serde::Deserialize;
use uuid::Uuid;

use super::{
    err, ChallengeSigner, ZauthError, ZauthSignIn, CHALLENGE_PATH, LOGIN_PATH, MIN_REMAINING_SECS,
    REFRESH_PATH,
};

/// How long zauth has to answer each call.
const ZAUTH_REQUEST_TIMEOUT: Duration = Duration::from_secs(10);
/// The most of a zauth error body kept in an error message.
const MAX_ERROR_BODY: usize = 300;

/// One zauth session: its access token, when that expires (Unix seconds)
/// and what refreshes it.
#[derive(Clone)]
pub(super) struct Session {
    pub(super) access_token: String,
    pub(super) exp: i64,
    refresh_token: Option<String>,
    session_id: Option<Uuid>,
}

impl Session {
    /// Seconds left before the access token expires.
    pub(super) fn seconds_left(&self) -> i64 {
        self.exp - now_secs()
    }

    /// The refresh token and session id, when zauth gave both.
    pub(super) fn refresh_handle(&self) -> Option<(&str, Uuid)> {
        Some((self.refresh_token.as_deref()?, self.session_id?))
    }
}

#[derive(Deserialize)]
struct ChallengeAnswer {
    challenge_id: Uuid,
    challenge: String,
}

#[derive(Deserialize)]
struct TokenAnswer {
    access_token: String,
    #[serde(default)]
    refresh_token: Option<String>,
    #[serde(default)]
    session_id: Option<Uuid>,
    #[serde(default)]
    expires_at: Option<String>,
}

/// The claims the gateway reads to manage its cache.
#[derive(Deserialize)]
pub(super) struct TokenClaims {
    #[serde(default)]
    pub(super) aud: Option<Audience>,
    #[serde(default)]
    exp: Option<i64>,
}

#[derive(Deserialize)]
#[serde(untagged)]
pub(super) enum Audience {
    One(String),
    Many(Vec<String>),
}

impl Audience {
    pub(super) fn contains(&self, wanted: &str) -> bool {
        match self {
            Audience::One(aud) => aud == wanted,
            Audience::Many(auds) => auds.iter().any(|aud| aud == wanted),
        }
    }

    fn describe(&self) -> String {
        match self {
            Audience::One(aud) => aud.clone(),
            Audience::Many(auds) => auds.join(","),
        }
    }
}

pub(super) fn now_secs() -> i64 {
    chrono::Utc::now().timestamp()
}

/// A challenge sign-in with the machine key.
pub(super) async fn login(
    http: &reqwest::Client,
    sign_in: &ZauthSignIn,
    signer: &dyn ChallengeSigner,
) -> Result<Session, ZauthError> {
    let challenge: ChallengeAnswer = read_answer(
        http.get(sign_in.url(CHALLENGE_PATH))
            .query(&[("machine_id", sign_in.machine_id.to_string())])
            .timeout(ZAUTH_REQUEST_TIMEOUT)
            .send()
            .await,
        "challenge",
    )
    .await?;

    let signature = signer.sign_challenge(&challenge.challenge)?;
    let body = serde_json::json!({
        "challenge_id": challenge.challenge_id,
        "machine_id": sign_in.machine_id,
        "signature": signature,
        "audience": sign_in.audience,
    });
    let answer: TokenAnswer = read_answer(
        http.post(sign_in.url(LOGIN_PATH))
            .timeout(ZAUTH_REQUEST_TIMEOUT)
            .json(&body)
            .send()
            .await,
        "machine sign-in",
    )
    .await?;

    let session = session_from(sign_in, answer, None)?;
    tracing::info!(
        machine_id = %sign_in.machine_id,
        audience = %sign_in.audience,
        expires_in = session.seconds_left(),
        "Signed in to zauth for zpay"
    );
    Ok(session)
}

/// A new access token for the session `session_id`.
pub(super) async fn refresh(
    http: &reqwest::Client,
    sign_in: &ZauthSignIn,
    refresh_token: &str,
    session_id: Uuid,
) -> Result<Session, ZauthError> {
    let body = serde_json::json!({
        "refresh_token": refresh_token,
        "session_id": session_id,
        "machine_id": sign_in.machine_id,
    });
    let answer: TokenAnswer = read_answer(
        http.post(sign_in.url(REFRESH_PATH))
            .timeout(ZAUTH_REQUEST_TIMEOUT)
            .json(&body)
            .send()
            .await,
        "refresh",
    )
    .await?;
    let session = session_from(sign_in, answer, Some(session_id))?;
    tracing::debug!(
        expires_in = session.seconds_left(),
        "Refreshed the zauth token for zpay"
    );
    Ok(session)
}

async fn read_answer<T: serde::de::DeserializeOwned>(
    response: Result<reqwest::Response, reqwest::Error>,
    what: &str,
) -> Result<T, ZauthError> {
    let response = response.map_err(|e| err(format!("zauth {what} unreachable: {e}")))?;
    let status = response.status();
    if !status.is_success() {
        // zauth's error bodies are its own messages, never a token.
        let body = response.text().await.unwrap_or_default();
        return Err(err(format!(
            "zauth {what} failed ({status}): {}",
            truncate(&body)
        )));
    }
    response
        .json::<T>()
        .await
        .map_err(|e| err(format!("zauth {what} answer unreadable: {e}")))
}

/// Check the issued token's audience and work out when it expires.
fn session_from(
    sign_in: &ZauthSignIn,
    answer: TokenAnswer,
    known_session_id: Option<Uuid>,
) -> Result<Session, ZauthError> {
    let claims = token_claims(&answer.access_token)?;
    check_audience(sign_in, claims.aud.as_ref())?;
    let exp = claims
        .exp
        .or_else(|| {
            answer
                .expires_at
                .as_deref()
                .and_then(|at| chrono::DateTime::parse_from_rfc3339(at).ok())
                .map(|at| at.timestamp())
        })
        .ok_or_else(|| err("zauth issued a token without an expiry"))?;
    let session = Session {
        access_token: answer.access_token,
        exp,
        refresh_token: answer.refresh_token,
        session_id: answer.session_id.or(known_session_id),
    };
    let left = session.seconds_left();
    if left <= MIN_REMAINING_SECS {
        return Err(err(format!(
            "zauth issued a token that expires in {left}s; at least {MIN_REMAINING_SECS}s needed"
        )));
    }
    Ok(session)
}

fn check_audience(sign_in: &ZauthSignIn, aud: Option<&Audience>) -> Result<(), ZauthError> {
    match aud {
        Some(aud) if aud.contains(&sign_in.audience) => Ok(()),
        Some(aud) => Err(err(format!(
            "zauth issued a token for audience '{}', not '{}': zauth must issue {} tokens to \
             machine {}",
            aud.describe(),
            sign_in.audience,
            sign_in.audience,
            sign_in.machine_id
        ))),
        None => Err(err(format!(
            "zauth issued a token without an audience; zpay needs '{}'",
            sign_in.audience
        ))),
    }
}

/// The claims of a JWT, read without checking its signature: zpay checks
/// it; the gateway only needs `aud` and `exp` to manage its cache.
pub(super) fn token_claims(token: &str) -> Result<TokenClaims, ZauthError> {
    let payload = token
        .split('.')
        .nth(1)
        .ok_or_else(|| err("zauth access token is not a JWT"))?;
    let bytes = base64::engine::general_purpose::URL_SAFE_NO_PAD
        .decode(payload.trim_end_matches('='))
        .map_err(|_| err("zauth access token payload is not base64url"))?;
    serde_json::from_slice(&bytes).map_err(|e| err(format!("zauth access token claims: {e}")))
}

fn truncate(body: &str) -> &str {
    let mut end = body.len().min(MAX_ERROR_BODY);
    while !body.is_char_boundary(end) {
        end -= 1;
    }
    body.get(..end).unwrap_or_default()
}
