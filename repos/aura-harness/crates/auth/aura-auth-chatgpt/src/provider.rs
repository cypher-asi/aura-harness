//! [`SubscriptionProvider`] implementation for ChatGPT plans via Codex.

use crate::{
    identity, AUTHORIZE_URL, AUTH_BASE, CLIENT_ID, ORIGINATOR, REDIRECT_PORTS, SCOPE, TOKEN_URL,
    USER_AGENT,
};
use async_trait::async_trait;
use aura_auth_kit::http;
use aura_core_auth::{
    AuthError, AuthorizationRequest, CallbackParams, DeviceLogin, InferenceCredential, LinkGrant,
    LinkedAccount, LoopbackRedirect, OAuthTokens, ProviderKind, RedirectStrategy,
    SubscriptionProvider, CHATGPT_ACCOUNT_HEADER,
};
use chrono::{Duration, Utc};
use serde::Deserialize;
use serde_json::Value;

pub(super) const NAME: &str = "ChatGPT";

const REDIRECT: LoopbackRedirect = LoopbackRedirect {
    host: "127.0.0.1",
    path: "/auth/callback",
    ports: REDIRECT_PORTS,
};

#[derive(Deserialize)]
struct TokenResponse {
    access_token: String,
    #[serde(default)]
    refresh_token: String,
    #[serde(default)]
    id_token: String,
    #[serde(default)]
    scope: String,
    #[serde(default)]
    token_type: String,
    #[serde(default, deserialize_with = "flexible_i64")]
    expires_in: i64,
}

/// Codex sign-in for a ChatGPT plan.
pub struct ChatgptProvider {
    auth_base: String,
    authorize_url: String,
    token_url: String,
}

impl Default for ChatgptProvider {
    fn default() -> Self {
        Self::new()
    }
}

impl ChatgptProvider {
    /// Production provider.
    #[must_use]
    pub fn new() -> Self {
        Self {
            auth_base: AUTH_BASE.into(),
            authorize_url: AUTHORIZE_URL.into(),
            token_url: TOKEN_URL.into(),
        }
    }

    /// Provider pointed at a credential-free numeric-loopback test server.
    ///
    /// # Errors
    ///
    /// Returns [`AuthError::Invalid`] for any other origin.
    pub fn fixture(base: &str) -> Result<Self, AuthError> {
        let url =
            url::Url::parse(base).map_err(|_| AuthError::Invalid("Invalid fixture URL".into()))?;
        if url.scheme() != "http"
            || url.host_str() != Some("127.0.0.1")
            || !url.username().is_empty()
            || url.password().is_some()
            || url.query().is_some()
        {
            return Err(AuthError::Invalid(
                "Fixture endpoints must use numeric loopback HTTP".into(),
            ));
        }
        let base = base.trim_end_matches('/').to_string();
        Ok(Self {
            authorize_url: format!("{base}/oauth/authorize"),
            token_url: format!("{base}/oauth/token"),
            auth_base: base,
        })
    }

    pub(super) fn auth_base(&self) -> &str {
        &self.auth_base
    }

    pub(super) async fn post_json(
        &self,
        path: &str,
        body: &Value,
    ) -> Result<reqwest::Response, AuthError> {
        identified(http::client()?.post(format!("{}{path}", self.auth_base)))
            .json(body)
            .send()
            .await
            .map_err(|e| http::unavailable(NAME, &e))
    }

    async fn metadata(&self) -> Result<Value, AuthError> {
        let response = identified(http::client()?.get(format!(
            "{}/.well-known/openid-configuration",
            self.auth_base
        )))
        .send()
        .await
        .map_err(|e| http::unavailable(NAME, &e))?;
        if !response.status().is_success() {
            return Err(AuthError::Unavailable(
                "ChatGPT authentication metadata unavailable".into(),
            ));
        }
        http::json(NAME, response).await
    }

    fn check_auth_url(&self, candidate: &str) -> Result<(), AuthError> {
        let base = url::Url::parse(&self.auth_base)
            .map_err(|_| AuthError::Invalid("Invalid authority".into()))?;
        let url = url::Url::parse(candidate)
            .map_err(|_| AuthError::Invalid("Invalid authority URL".into()))?;
        if url.origin() != base.origin() || !url.username().is_empty() || url.password().is_some() {
            return Err(AuthError::Invalid(
                "Authentication endpoint has an unexpected origin".into(),
            ));
        }
        Ok(())
    }

    async fn verify_identity(
        &self,
        id_token: &str,
        client: &str,
        nonce: Option<&str>,
    ) -> Result<identity::Claims, AuthError> {
        let metadata = self.metadata().await?;
        if metadata["issuer"] != self.auth_base.as_str() {
            return Err(AuthError::Invalid(
                "ChatGPT identity could not be verified".into(),
            ));
        }
        let jwks_uri = metadata["jwks_uri"]
            .as_str()
            .ok_or_else(|| AuthError::Invalid("ChatGPT identity could not be verified".into()))?;
        self.check_auth_url(jwks_uri)?;
        let response = identified(http::client()?.get(jwks_uri))
            .send()
            .await
            .map_err(|e| http::unavailable(NAME, &e))?;
        if !response.status().is_success() {
            return Err(AuthError::Invalid(
                "ChatGPT identity could not be verified".into(),
            ));
        }
        let keys: jsonwebtoken::jwk::JwkSet = http::json(NAME, response).await?;
        identity::verify(id_token, &keys, &self.auth_base, client, nonce)
    }

    async fn token_request(&self, form: &[(&str, &str)]) -> Result<reqwest::Response, AuthError> {
        identified(http::client()?.post(&self.token_url))
            .form(form)
            .send()
            .await
            .map_err(|e| http::unavailable(NAME, &e))
    }

    pub(super) async fn grant_from_code(
        &self,
        client_id: &str,
        code: &str,
        redirect_uri: &str,
        verifier: &str,
        nonce: Option<&str>,
    ) -> Result<LinkGrant, AuthError> {
        let response = self
            .token_request(&[
                ("grant_type", "authorization_code"),
                ("client_id", client_id),
                ("code", code),
                ("redirect_uri", redirect_uri),
                ("code_verifier", verifier),
            ])
            .await?;
        if !response.status().is_success() {
            return Err(AuthError::Rejected {
                status: response.status().as_u16(),
                code: "code_exchange_failed".into(),
                message: "ChatGPT code exchange failed; start sign-in again".into(),
            });
        }
        let tokens = into_tokens(http::json(NAME, response).await?, "")?;
        self.grant(client_id, tokens, nonce).await
    }

    async fn grant(
        &self,
        client_id: &str,
        tokens: OAuthTokens,
        nonce: Option<&str>,
    ) -> Result<LinkGrant, AuthError> {
        let id_token = tokens
            .id_token
            .as_deref()
            .ok_or_else(|| AuthError::Malformed("ChatGPT returned no identity".into()))?;
        let claims = self.verify_identity(id_token, client_id, nonce).await?;
        let account = identity::account_id(id_token)
            .ok_or_else(|| AuthError::Malformed("ChatGPT returned no account".into()))?;
        Ok(LinkGrant {
            plan_enabled: true,
            tokens,
            subject: Some(account),
            label: Some(claims.email).filter(|e| !e.is_empty()),
            client_id: client_id.to_string(),
        })
    }
}

fn identified(builder: reqwest::RequestBuilder) -> reqwest::RequestBuilder {
    builder
        .header("user-agent", USER_AGENT)
        .header("originator", ORIGINATOR)
}

fn into_tokens(response: TokenResponse, previous_scope: &str) -> Result<OAuthTokens, AuthError> {
    let bearer =
        response.token_type.is_empty() || response.token_type.eq_ignore_ascii_case("bearer");
    if !bearer || response.access_token.is_empty() || response.expires_in <= 0 {
        return Err(AuthError::Malformed(
            "ChatGPT returned incomplete credentials".into(),
        ));
    }
    let scope = if response.scope.is_empty() {
        previous_scope.to_string()
    } else {
        response.scope
    };
    let now = Utc::now();
    Ok(OAuthTokens {
        access_token: response.access_token,
        refresh_token: Some(response.refresh_token).filter(|t| !t.is_empty()),
        id_token: Some(response.id_token).filter(|t| !t.is_empty()),
        scope,
        expires_at: now + Duration::seconds(response.expires_in),
        issued_at: Some(now),
    })
}

fn flexible_i64<'de, D: serde::Deserializer<'de>>(deserializer: D) -> Result<i64, D::Error> {
    let value = Value::deserialize(deserializer)?;
    match value {
        Value::Null => Ok(0),
        Value::Number(n) => n
            .as_i64()
            .ok_or_else(|| serde::de::Error::custom("expires_in")),
        Value::String(s) if s.is_empty() => Ok(0),
        Value::String(s) => s.parse().map_err(serde::de::Error::custom),
        _ => Err(serde::de::Error::custom("expires_in")),
    }
}

fn static_headers() -> Vec<(String, String)> {
    vec![
        ("originator".into(), ORIGINATOR.into()),
        ("User-Agent".into(), USER_AGENT.into()),
    ]
}

#[async_trait]
impl SubscriptionProvider for ChatgptProvider {
    fn kind(&self) -> ProviderKind {
        ProviderKind::Chatgpt
    }

    fn redirect(&self) -> RedirectStrategy {
        RedirectStrategy {
            loopback: Some(REDIRECT),
            manual: None,
        }
    }

    fn uses_device_code(&self) -> bool {
        true
    }

    fn client_id(&self, _previous: Option<&str>) -> String {
        CLIENT_ID.to_string()
    }

    fn authorization_url(&self, request: &AuthorizationRequest) -> Result<String, AuthError> {
        let mut url = url::Url::parse(&self.authorize_url)
            .map_err(|_| AuthError::Invalid("Invalid ChatGPT authority".into()))?;
        {
            let mut query = url.query_pairs_mut();
            query.extend_pairs([
                ("response_type", "code"),
                ("client_id", request.client_id.as_str()),
                ("redirect_uri", request.redirect_uri.as_str()),
                ("scope", SCOPE),
                ("code_challenge", request.code_challenge.as_str()),
                ("code_challenge_method", "S256"),
                ("state", request.state.as_str()),
                ("nonce", request.nonce.as_str()),
                ("id_token_add_organizations", "true"),
                ("codex_cli_simplified_flow", "true"),
                ("originator", ORIGINATOR),
            ]);
            if let Some(hint) = &request.login_hint {
                query.append_pair("login_hint", hint);
            }
        }
        Ok(url.into())
    }

    async fn exchange(
        &self,
        request: &AuthorizationRequest,
        callback: &CallbackParams,
    ) -> Result<LinkGrant, AuthError> {
        if callback.error.is_some() {
            return Err(AuthError::Declined("ChatGPT sign-in was declined".into()));
        }
        let code = callback
            .code
            .as_deref()
            .filter(|c| !c.is_empty() && c.len() <= 8192)
            .ok_or_else(|| AuthError::Invalid("Missing authorization code".into()))?;
        self.grant_from_code(
            &request.client_id,
            code,
            &request.redirect_uri,
            &request.code_verifier,
            Some(&request.nonce),
        )
        .await
    }

    async fn refresh(
        &self,
        account: &LinkedAccount,
        tokens: &OAuthTokens,
    ) -> Result<LinkGrant, AuthError> {
        if account.client_id != CLIENT_ID {
            return Err(AuthError::ReauthRequired(
                "ChatGPT sign-in changed; run `aura login chatgpt` again".into(),
            ));
        }
        let refresh_token = tokens.refresh_token.as_deref().ok_or_else(|| {
            AuthError::ReauthRequired(
                "ChatGPT did not grant renewable access; run `aura login chatgpt` again".into(),
            )
        })?;
        let response = self
            .token_request(&[
                ("grant_type", "refresh_token"),
                ("client_id", CLIENT_ID),
                ("refresh_token", refresh_token),
            ])
            .await?;
        if !response.status().is_success() {
            return Err(http::refresh_failure(NAME, response).await);
        }
        self.refreshed(account, tokens, http::json(NAME, response).await?)
            .await
    }

    async fn start_device(&self, client_id: &str) -> Result<DeviceLogin, AuthError> {
        self.request_device(client_id).await
    }

    async fn complete_device(&self, login: &DeviceLogin) -> Result<LinkGrant, AuthError> {
        self.finish_device(login).await
    }

    async fn revoke(&self, account: &LinkedAccount, tokens: &OAuthTokens) {
        let Some(refresh_token) = tokens.refresh_token.as_deref() else {
            return;
        };
        let Ok(metadata) = self.metadata().await else {
            return;
        };
        let Some(endpoint) = metadata["revocation_endpoint"].as_str() else {
            return;
        };
        if self.check_auth_url(endpoint).is_err() {
            return;
        }
        let Ok(client) = http::client() else {
            return;
        };
        let result = identified(client.post(endpoint))
            .form(&[
                ("token", refresh_token),
                ("token_type_hint", "refresh_token"),
                ("client_id", account.client_id.as_str()),
            ])
            .send()
            .await;
        if let Err(e) = result {
            tracing::debug!(error = %e, "ChatGPT revocation failed (best-effort)");
        }
    }

    async fn plan_tier(&self, tokens: &OAuthTokens) -> Option<String> {
        let plan = identity::plan_type(tokens.id_token.as_deref()?)?;
        aura_auth_kit::plan_label(&plan)
    }

    fn credential(&self, tokens: &OAuthTokens) -> InferenceCredential {
        let mut headers = static_headers();
        if let Some(account) = tokens.id_token.as_deref().and_then(identity::account_id) {
            headers.insert(0, (CHATGPT_ACCOUNT_HEADER.into(), account));
        }
        InferenceCredential {
            provider: ProviderKind::Chatgpt,
            bearer: tokens.access_token.clone(),
            headers,
            system_preamble: None,
        }
    }
}

impl ChatgptProvider {
    async fn refreshed(
        &self,
        account: &LinkedAccount,
        previous: &OAuthTokens,
        body: TokenResponse,
    ) -> Result<LinkGrant, AuthError> {
        let mut renewed = into_tokens(body, &previous.scope)?;
        if renewed.refresh_token.is_none() {
            renewed.refresh_token.clone_from(&previous.refresh_token);
        }
        if renewed.id_token.is_none() {
            renewed.id_token.clone_from(&previous.id_token);
        }
        let Some(id_token) = renewed.id_token.clone() else {
            return Err(AuthError::Malformed("ChatGPT returned no identity".into()));
        };
        self.verify_identity(&id_token, CLIENT_ID, None).await?;
        let account_id = identity::account_id(&id_token)
            .ok_or_else(|| AuthError::Malformed("ChatGPT returned no account".into()))?;
        if !account.subject.is_empty() && account_id != account.subject {
            return Err(AuthError::ReauthRequired(
                "ChatGPT account changed; run `aura login chatgpt` again".into(),
            ));
        }
        Ok(LinkGrant {
            plan_enabled: true,
            tokens: renewed,
            subject: None,
            label: None,
            client_id: CLIENT_ID.to_string(),
        })
    }
}

#[cfg(test)]
mod tests;
