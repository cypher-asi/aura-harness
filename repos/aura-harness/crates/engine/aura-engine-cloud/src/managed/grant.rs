//! Agent launch and recovery have a single authority for the provider's lifetime.
//! A missing, expired or refused grant never selects desktop credentials.
use super::{CloudError, CloudResult, ManagedProvider, TIMEOUT};
use aura_core_auth::Owner;
use reqwest::{Method, RequestBuilder};
use std::sync::Arc;

/// The serving hub's owner and proof signer, supplied by the app.
#[async_trait::async_trait]
pub trait AgentGrant: Send + Sync {
    /// The origin pinned at activation.
    fn origin(&self) -> &str;
    /// The grant subject, not a local vault identity.
    fn owner(&self) -> Owner;
    /// Sign a request to an agent or runner follow route on the pinned origin.
    ///
    /// # Errors
    /// Refuses other routes and failed token exchanges.
    async fn request(&self, method: Method, path: &str) -> CloudResult<RequestBuilder>;
}

impl ManagedProvider {
    pub(crate) fn with_grant(mut self, grant: Arc<dyn AgentGrant>) -> CloudResult<Self> {
        if matches!(grant.owner(), Owner::Local) || grant.origin().is_empty() {
            return Err(CloudError::Auth("Missing cloud hub grant identity".into()));
        }
        self.endpoint = format!("{}/v1/cloud/fleet", grant.origin());
        self.grant = Some(grant);
        Ok(self)
    }

    pub(crate) fn grant_backed(&self) -> bool {
        self.grant.is_some()
    }

    pub(super) fn owner(&self) -> Owner {
        self.grant
            .as_ref()
            .map_or_else(|| self.auth.owner(), |grant| grant.owner())
    }

    pub(super) async fn agent_request(
        &self,
        method: Method,
        url: String,
    ) -> CloudResult<RequestBuilder> {
        if let Some(grant) = &self.grant {
            let path = url
                .strip_prefix(grant.origin())
                .ok_or_else(|| CloudError::Auth("Wrong grant origin".into()))?;
            return Ok(grant.request(method, path).await?.timeout(TIMEOUT));
        }
        let token = self.zid_token().await?;
        Ok(self.client.request(method, url).bearer_auth(token.as_str()))
    }

    pub(super) async fn zid_token(&self) -> CloudResult<zeroize::Zeroizing<String>> {
        if self.grant.is_some() {
            return Err(CloudError::Auth(
                "Desktop credentials unavailable on cloud hub".into(),
            ));
        }
        self.auth
            .zid_access_token(330)
            .await
            .map_err(|_| CloudError::Auth("could not renew ZID session".into()))?
            .filter(|token| !token.trim().is_empty())
            .ok_or_else(|| CloudError::Auth(aura_config::ZID_REQUIRED_NOTICE.into()))
    }
}
