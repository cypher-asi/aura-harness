//! [`SubscriptionProvider`] implementation for Grok plans.

use crate::{
    API_BASE, AUTHORIZE_URL, CLIENT_ID, DEVICE_URL, GROK_PROXY_HEADERS, REFERRER, REVOKE_URL,
    SCOPE, TOKEN_URL, USERINFO_URL,
};
use async_trait::async_trait;
use aura_auth_kit::http;
use aura_core_auth::{
    AuthError, AuthorizationRequest, CallbackParams, DeviceLogin, InferenceCredential, LinkGrant,
    LinkedAccount, LoopbackRedirect, OAuthTokens, ProviderKind, RedirectStrategy,
    SubscriptionProvider,
};
use chrono::{Duration, Utc};
use serde::Deserialize;
use serde_json::Value;

pub(super) const NAME: &str = "Grok";

const REDIRECT: LoopbackRedirect = LoopbackRedirect {
    host: "127.0.0.1",
    path: "/callback",
    ports: &[],
};

#[derive(Deserialize)]
pub(super) struct TokenResponse {
    access_token: String,
    #[serde(default)]
    refresh_token: String,
    #[serde(default)]
    id_token: String,
    #[serde(default)]
    scope: String,
    #[serde(default)]
    expires_in: i64,
}

#[derive(Default, Deserialize)]
struct UserInfo {
    #[serde(default)]
    sub: String,
    #[serde(default)]
    email: String,
}

/// SuperGrok / X Premium sign-in.
pub struct GrokProvider {
    authorize_url: String,
    pub(super) token_url: String,
    pub(super) device_url: String,
    userinfo_url: String,
    revoke_url: String,
    billing_url: String,
}

impl Default for GrokProvider {
    fn default() -> Self {
        Self::new()
    }
}

impl GrokProvider {
    /// Production provider.
    #[must_use]
    pub fn new() -> Self {
        Self {
            authorize_url: AUTHORIZE_URL.into(),
            token_url: TOKEN_URL.into(),
            device_url: DEVICE_URL.into(),
            userinfo_url: USERINFO_URL.into(),
            revoke_url: REVOKE_URL.into(),
            billing_url: format!("{API_BASE}/billing?format=credits"),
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
        let base = base.trim_end_matches('/');
        Ok(Self {
            authorize_url: format!("{base}/oauth2/authorize"),
            token_url: format!("{base}/oauth2/token"),
            device_url: format!("{base}/oauth2/device/code"),
            userinfo_url: format!("{base}/oauth2/userinfo"),
            revoke_url: format!("{base}/oauth2/revoke"),
            billing_url: format!("{base}/billing?format=credits"),
        })
    }

    async fn token_form(&self, form: &[(&str, &str)]) -> Result<reqwest::Response, AuthError> {
        http::client()?
            .post(&self.token_url)
            .form(form)
            .send()
            .await
            .map_err(|e| http::unavailable(NAME, &e))
    }

    async fn userinfo(&self, tokens: &OAuthTokens) -> Option<reqwest::Response> {
        http::client()
            .ok()?
            .get(&self.userinfo_url)
            .bearer_auth(&tokens.access_token)
            .send()
            .await
            .ok()
    }

    pub(super) async fn grant(
        &self,
        client_id: &str,
        tokens: OAuthTokens,
    ) -> Result<LinkGrant, AuthError> {
        if !crate::can_infer(&tokens) {
            return Err(AuthError::ReauthRequired(
                "Grok requires grok-cli:access and api:access. Sign in again in Profile > Plans."
                    .into(),
            ));
        }
        let info = match self.userinfo(&tokens).await {
            Some(response) if response.status().is_success() => {
                http::json::<UserInfo>(NAME, response).await.ok()
            }
            _ => None,
        };
        let info = info.filter(|u| !u.sub.trim().is_empty()).ok_or_else(|| {
            AuthError::Unavailable(
                "Could not verify the Grok account. Please sign in again.".into(),
            )
        })?;
        Ok(LinkGrant {
            plan_enabled: true,
            subject: Some(info.sub),
            label: Some(info.email).filter(|s| !s.is_empty()),
            tokens,
            client_id: client_id.to_string(),
        })
    }
}

pub(super) fn into_tokens(
    response: TokenResponse,
    previous_scope: &str,
) -> Result<OAuthTokens, AuthError> {
    if response.access_token.is_empty() || response.expires_in <= 0 {
        return Err(AuthError::Malformed(
            "Grok returned incomplete credentials".into(),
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

fn billing_tier(body: &Value) -> Option<String> {
    let raw = body["subscriptionTier"]
        .as_str()
        .or_else(|| body["subscription_tier"].as_str())
        .or_else(|| body["config"]["subscriptionTier"].as_str())?;
    aura_auth_kit::plan_label(raw)
}

#[async_trait]
impl SubscriptionProvider for GrokProvider {
    fn kind(&self) -> ProviderKind {
        ProviderKind::Grok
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
            .map_err(|_| AuthError::Invalid("Invalid Grok authority".into()))?;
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
                ("referrer", REFERRER),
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
            return Err(AuthError::Declined("Grok sign-in was declined".into()));
        }
        let code = callback
            .code
            .as_deref()
            .filter(|c| !c.is_empty() && c.len() <= 8192)
            .ok_or_else(|| AuthError::Invalid("Missing authorization code".into()))?;
        let response = self
            .token_form(&[
                ("grant_type", "authorization_code"),
                ("code", code),
                ("redirect_uri", request.redirect_uri.as_str()),
                ("client_id", request.client_id.as_str()),
                ("code_verifier", request.code_verifier.as_str()),
            ])
            .await?;
        if !response.status().is_success() {
            return Err(AuthError::Rejected {
                status: response.status().as_u16(),
                code: "code_exchange_failed".into(),
                message: "Grok code exchange failed; start sign-in again".into(),
            });
        }
        let tokens = into_tokens(http::json(NAME, response).await?, SCOPE)?;
        self.grant(&request.client_id, tokens).await
    }

    async fn refresh(
        &self,
        account: &LinkedAccount,
        tokens: &OAuthTokens,
    ) -> Result<LinkGrant, AuthError> {
        if account.client_id != CLIENT_ID {
            return Err(AuthError::ReauthRequired(
                "Grok sign-in changed; run `aura login grok` again".into(),
            ));
        }
        let refresh_token = tokens.refresh_token.as_deref().ok_or_else(|| {
            AuthError::ReauthRequired(
                "Grok did not grant renewable access; run `aura login grok` again".into(),
            )
        })?;
        let response = self
            .token_form(&[
                ("grant_type", "refresh_token"),
                ("client_id", CLIENT_ID),
                ("refresh_token", refresh_token),
            ])
            .await?;
        if !response.status().is_success() {
            return Err(http::refresh_failure(NAME, response).await);
        }
        let mut renewed = into_tokens(http::json(NAME, response).await?, &tokens.scope)?;
        if renewed.refresh_token.is_none() {
            renewed.refresh_token.clone_from(&tokens.refresh_token);
        }
        if renewed.id_token.is_none() {
            renewed.id_token.clone_from(&tokens.id_token);
        }
        if let Some(response) = self.userinfo(&renewed).await {
            if response.status().is_success() {
                if let Ok(info) = response.json::<UserInfo>().await {
                    if !info.sub.is_empty()
                        && !account.subject.is_empty()
                        && info.sub != account.subject
                    {
                        return Err(AuthError::ReauthRequired(
                            "Grok account changed; run `aura login grok` again".into(),
                        ));
                    }
                }
            }
        }
        Ok(LinkGrant {
            plan_enabled: crate::can_infer(&renewed),
            tokens: renewed,
            subject: None,
            label: None,
            client_id: CLIENT_ID.to_string(),
        })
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
        let Ok(client) = http::client() else {
            return;
        };
        let result = client
            .post(&self.revoke_url)
            .form(&[
                ("token", refresh_token),
                ("token_type_hint", "refresh_token"),
                ("client_id", account.client_id.as_str()),
            ])
            .send()
            .await;
        if let Err(e) = result {
            tracing::debug!(error = %e, "Grok revocation failed (best-effort)");
        }
    }

    async fn plan_tier(&self, tokens: &OAuthTokens) -> Option<String> {
        let mut request = http::client()
            .ok()?
            .get(&self.billing_url)
            .bearer_auth(&tokens.access_token);
        for &(name, value) in GROK_PROXY_HEADERS {
            request = request.header(name, value);
        }
        let response = request.send().await.ok()?;
        if !response.status().is_success() {
            return None;
        }
        billing_tier(&response.json::<Value>().await.ok()?)
    }

    async fn token_works(&self, tokens: &OAuthTokens) -> Option<bool> {
        let status = self.userinfo(tokens).await?.status();
        if status.is_success() {
            Some(true)
        } else if status == reqwest::StatusCode::UNAUTHORIZED {
            Some(false)
        } else {
            None
        }
    }

    fn credential(&self, tokens: &OAuthTokens) -> InferenceCredential {
        InferenceCredential {
            provider: ProviderKind::Grok,
            bearer: tokens.access_token.clone(),
            headers: GROK_PROXY_HEADERS
                .iter()
                .map(|&(name, value)| (name.into(), value.into()))
                .collect(),
            system_preamble: None,
        }
    }
}

#[cfg(test)]
mod tests;
