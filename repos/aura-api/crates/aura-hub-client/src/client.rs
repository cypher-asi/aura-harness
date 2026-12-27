//! [`HubApi`]: the hub calling aura-api with its hub token.

use crate::{answer, http, transport, trimmed, HubApiError, HubKey};
use reqwest::Method;
use serde_json::{json, Value};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use tokio::sync::Mutex;

/// The route assertions are exchanged at.
pub const TOKEN_PATH: &str = "/v1/hub/token";

/// aura-api's code for a hub token without the route's scope.
pub const INSUFFICIENT_SCOPE: &str = "INSUFFICIENT_SCOPE";

/// How long an assertion lives: aura-api takes at most 60 s.
const ASSERTION_SECS: u64 = 60;

/// A token is exchanged again this long before it expires.
const RENEW_BEFORE: Duration = Duration::from_secs(60);

/// Who the hub is to aura-api: its id and its user, as the grant says.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HubIdentity {
    /// aura-api's origin, `https://host[:port]`.
    pub origin: String,
    /// The hub's id (the `hubs` row's `hub_id`).
    pub hub_id: String,
    /// Its user, a ZID identity id (the grant's `user`).
    pub user: String,
}

pub(crate) const RUNNER_FOLLOW: &str = "hub:runner-follow";
pub(crate) const AGENT_LAUNCH: &str = "hub:agent-launch";

struct Held {
    token: String,
    renew_at: Instant,
    scope: String,
    recheck_at: Instant,
}

impl Held {
    fn usable(&self, now: Instant, required: Option<&str>) -> bool {
        now < self.renew_at
            && (now < self.recheck_at
                || required
                    .is_none_or(|need| self.scope.split_ascii_whitespace().any(|s| s == need)))
    }
}

/// The hub's client for aura-api.
pub struct HubApi {
    http: reqwest::Client,
    identity: HubIdentity,
    key: HubKey,
    held: Mutex<Option<Held>>,
    /// Makes every `jti` this process signs unique.
    started: u128,
    next: AtomicU64,
}

impl std::fmt::Debug for HubApi {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("HubApi")
            .field("identity", &self.identity)
            .finish_non_exhaustive()
    }
}

impl HubApi {
    /// A client for `identity`, signing with `key`, each call bounded by
    /// `timeout`.
    ///
    /// # Errors
    /// [`HubApiError::Transport`] when the HTTP client can't be built.
    pub fn new(identity: HubIdentity, key: HubKey, timeout: Duration) -> Result<Self, HubApiError> {
        Ok(Self {
            http: http(timeout)?,
            identity: HubIdentity {
                origin: trimmed(&identity.origin),
                ..identity
            },
            key,
            held: Mutex::new(None),
            started: SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map_or(0, |since| since.as_nanos()),
            next: AtomicU64::new(0),
        })
    }

    /// Who it calls as.
    #[must_use]
    pub const fn identity(&self) -> &HubIdentity {
        &self.identity
    }

    /// Call `method path` with `body` (JSON) as the hub; the answer's
    /// JSON. A token refused as expired or replaced, or as lacking the
    /// route's scope, is exchanged once more and the call tried again: a
    /// grant its user widened since (a scope added when they renewed it)
    /// takes effect at once instead of when the held token runs out.
    ///
    /// # Errors
    /// [`HubApiError`]: the exchange or the call failed.
    pub async fn call(
        &self,
        method: Method,
        path: &str,
        body: Option<&Value>,
    ) -> Result<Value, HubApiError> {
        match self.call_once(method.clone(), path, body).await {
            Err(HubApiError::Refused { status, code, .. })
                if (status == 401 && code == "HUB_UNAUTHORIZED")
                    || (status == 403 && code == INSUFFICIENT_SCOPE) =>
            {
                *self.held.lock().await = None;
                self.call_once(method, path, body).await
            }
            other => other,
        }
    }

    /// Say the hub is up, and optionally that it now serves (`active`).
    ///
    /// # Errors
    /// As [`Self::call`].
    pub async fn heartbeat(&self, wire_version: u32, active: bool) -> Result<(), HubApiError> {
        let mut beat = json!({ "hub_id": self.identity.hub_id, "wire_version": wire_version });
        if active {
            beat["state"] = json!("active");
        }
        self.call(Method::POST, "/v1/hub/heartbeat", Some(&beat))
            .await
            .map(|_| ())
    }

    /// Reserve a coordinator's machine. The reservation does not bootstrap it.
    ///
    /// # Errors
    /// As [`Self::call`]; [`HubApiError::Malformed`] for an invalid agent id
    /// or machine name.
    pub async fn reserve_coordinator(&self, agent_id: &str) -> Result<String, HubApiError> {
        if agent_id.len() != 64
            || !agent_id
                .bytes()
                .all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
        {
            return Err(HubApiError::Malformed(
                "agent_id must be 64 lowercase hex characters".to_string(),
            ));
        }
        let body = json!({ "agent_id": agent_id });
        let answer = self
            .call(Method::POST, "/v1/hub/cloud/coordinator", Some(&body))
            .await?;
        answer["machine"]
            .as_str()
            .filter(|name| crate::is_machine_name(name))
            .map(str::to_string)
            .ok_or_else(|| HubApiError::Malformed("missing or invalid machine name".to_string()))
    }

    /// A token `agent_id`'s machine calls the model gateway with for one
    /// turn, instead of the user's ZID token (`docs/cloud-isolation.md`
    /// I7): it names the gateway as its only audience, the user and the
    /// agent, and lasts 15 minutes.
    ///
    /// # Errors
    /// As [`Self::call`]; [`HubApiError::Malformed`] without a token.
    pub async fn gateway_token(&self, agent_id: &str) -> Result<String, HubApiError> {
        let body = json!({ "agent_id": agent_id });
        let answer = self
            .call(Method::POST, "/v1/hub/gateway-token", Some(&body))
            .await?;
        answer["token"]
            .as_str()
            .map(str::to_string)
            .ok_or_else(|| HubApiError::Malformed("no gateway token".to_string()))
    }

    /// One op of the hub's record copy (`docs/cloud-isolation.md` I4).
    ///
    /// # Errors
    /// As [`Self::call`]; [`HubApiError::Malformed`] for an answer that
    /// isn't one.
    pub async fn records(
        &self,
        op: &str,
        ask: &crate::records::Ask,
    ) -> Result<crate::records::Answer, HubApiError> {
        let body = serde_json::to_value(ask)
            .map_err(|e| HubApiError::Malformed(format!("the ask: {e}")))?;
        let answer = self
            .call(Method::POST, &crate::records::path(op), Some(&body))
            .await?;
        if answer.is_null() {
            return Ok(crate::records::Answer::default());
        }
        serde_json::from_value(answer).map_err(|e| HubApiError::Malformed(format!("{op}: {e}")))
    }

    /// Sign a managed agent or runner follow request using the grant origin, never a caller's host.
    /// The fleet decodes its own bounded response and typed launch errors.
    ///
    /// # Errors
    /// The path is not a managed agent route or the token exchange failed.
    pub async fn agent_request(
        &self,
        method: Method,
        path: &str,
    ) -> Result<reqwest::RequestBuilder, HubApiError> {
        let scope = match path {
            "/v1/hub/cloud/runner" if method == Method::POST => RUNNER_FOLLOW,
            "/v1/cloud/vms" | "/v1/cloud/launches" => AGENT_LAUNCH,
            p if p.starts_with("/v1/cloud/launches/")
                && p.bytes()
                    .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'/' | b'-')) =>
            {
                AGENT_LAUNCH
            }
            _ => return Err(HubApiError::Malformed("invalid agent route".into())),
        };
        Ok(self
            .signed_request(method, path, Some(scope))
            .await?
            .header("x-aura-cloud-hub", "1"))
    }

    async fn signed_request(
        &self,
        method: Method,
        path: &str,
        required: Option<&str>,
    ) -> Result<reqwest::RequestBuilder, HubApiError> {
        // Fleet requests decode their own failures. Notice a widened grant
        // before signing, without replaying a mutation on an auth error.
        let token = self.token_for(required).await?;
        let url = format!("{}{path}", self.identity.origin);
        let proof = self.proof(method.as_str(), &url, &token);
        Ok(self
            .http
            .request(method, &url)
            .header("authorization", format!("DPoP {token}"))
            .header("dpop", proof))
    }

    async fn call_once(
        &self,
        method: Method,
        path: &str,
        body: Option<&Value>,
    ) -> Result<Value, HubApiError> {
        let mut request = self.signed_request(method, path, None).await?;
        if let Some(body) = body {
            request = request.json(body);
        }
        let response = request.send().await.map_err(|e| transport(path, &e))?;
        answer(response).await
    }

    /// The hub token, exchanged when none is held or it is near its end.
    ///
    /// # Errors
    /// [`HubApiError`]: the exchange failed; [`HubApiError::is_not_live`]
    /// when the grant is gone.
    pub async fn token(&self) -> Result<String, HubApiError> {
        self.token_for(None).await
    }

    async fn token_for(&self, required: Option<&str>) -> Result<String, HubApiError> {
        let mut held = self.held.lock().await;
        if let Some(held) = held.as_ref().filter(|h| h.usable(Instant::now(), required)) {
            return Ok(held.token.clone());
        }
        let exchanged = self.exchange().await?;
        let token = exchanged.token.clone();
        *held = Some(exchanged);
        Ok(token)
    }

    async fn exchange(&self) -> Result<Held, HubApiError> {
        let url = format!("{}{TOKEN_PATH}", self.identity.origin);
        let body = json!({ "assertion": self.assertion(&url) });
        let response = self
            .http
            .post(&url)
            .json(&body)
            .send()
            .await
            .map_err(|e| transport("exchanging the hub's assertion", &e))?;
        let answer = answer(response).await?;
        let token = answer["access_token"]
            .as_str()
            .ok_or_else(|| HubApiError::Malformed("no access_token".to_string()))?;
        let lasts = Duration::from_secs(answer["expires_in"].as_u64().unwrap_or(0));
        Ok(Held {
            token: token.to_string(),
            renew_at: Instant::now() + lasts.saturating_sub(RENEW_BEFORE),
            scope: answer["scope"].as_str().unwrap_or_default().into(),
            recheck_at: Instant::now() + Duration::from_secs(15),
        })
    }

    /// An assertion for the token route at `audience`.
    fn assertion(&self, audience: &str) -> String {
        let now = unix_now();
        let claims = json!({
            "iss": self.identity.hub_id, "sub": self.identity.user, "aud": audience,
            "jti": self.jti(), "iat": now, "exp": now + ASSERTION_SECS,
        });
        self.key
            .sign(&json!({ "alg": "EdDSA", "typ": "JWT" }), &claims)
    }

    /// A DPoP proof for `method url`, carrying `token`.
    fn proof(&self, method: &str, url: &str, token: &str) -> String {
        let header = json!({ "typ": "dpop+jwt", "alg": "EdDSA", "jwk": self.key.jwk() });
        let claims = json!({
            "htm": method, "htu": url, "iat": unix_now(), "jti": self.jti(),
            "ath": crate::sha256_b64(token),
        });
        self.key.sign(&header, &claims)
    }

    /// A `jti` no other proof or assertion of this key has: the hub, the
    /// process's start and a counter, hashed.
    fn jti(&self) -> String {
        let n = self.next.fetch_add(1, Ordering::Relaxed);
        crate::sha256_b64(&format!("{}:{}:{n}", self.identity.hub_id, self.started))
    }
}

fn unix_now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |since| since.as_secs())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_newly_delegated_route_refreshes_with_a_cooldown() {
        let now = Instant::now();
        let token = Held {
            token: String::new(),
            renew_at: now + Duration::from_secs(900),
            scope: format!("{AGENT_LAUNCH} {RUNNER_FOLLOW}-other"),
            recheck_at: now + Duration::from_secs(15),
        };
        assert!(token.usable(now, Some(RUNNER_FOLLOW)));
        assert!(!token.usable(token.recheck_at, Some(RUNNER_FOLLOW)));
        assert!(token.usable(token.recheck_at, Some(AGENT_LAUNCH)));
        assert!(token.usable(token.recheck_at, None));
        assert!(!token.usable(token.renew_at, None));
    }

    #[tokio::test]
    async fn the_hub_only_signs_the_exact_runner_post_on_its_pinned_origin() {
        let hub = HubApi::new(
            HubIdentity {
                origin: "https://hub.invalid".into(),
                user: "account".into(),
                hub_id: "test".into(),
            },
            HubKey::from_seed(&[1; 32]),
            Duration::from_secs(1),
        )
        .unwrap();
        let now = Instant::now();
        *hub.held.lock().await = Some(Held {
            token: "fixture".into(),
            renew_at: now + Duration::from_secs(900),
            scope: RUNNER_FOLLOW.into(),
            recheck_at: now,
        });
        let route = "/v1/hub/cloud/runner";
        let signed = hub
            .agent_request(Method::POST, route)
            .await
            .unwrap()
            .build()
            .unwrap();
        assert_eq!(
            signed.url().as_str(),
            "https://hub.invalid/v1/hub/cloud/runner"
        );
        assert_eq!(signed.headers()["authorization"], "DPoP fixture");
        assert!(signed.headers().contains_key("dpop"));
        assert_eq!(signed.headers()["x-aura-cloud-hub"], "1");
        for (method, path) in [
            (Method::GET, route),
            (Method::POST, "/v1/cloud/fleet/runner/managed"),
            (Method::POST, "/v1/hub/cloud/runner/prepare"),
            (Method::POST, "/v1/hub/cloud/runner?prepare"),
            (Method::POST, "https://foreign.invalid/v1/hub/cloud/runner"),
        ] {
            assert!(matches!(
                hub.agent_request(method, path).await,
                Err(HubApiError::Malformed(_))
            ));
        }
    }
}
