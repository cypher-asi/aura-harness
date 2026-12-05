//! Inference credentials for linked plans, refreshing tokens as needed.

use super::{refresh_lock, AuthManager, REFRESH_MARGIN_SECS};
use async_trait::async_trait;
use aura_core_auth::{
    AuthError as ProviderError, CredentialResolver, InferenceCredential, LinkGrant, LinkStatus,
    LinkedAccount, OAuthTokens, Owner, PlanAccount, ProviderKind, SubscriptionProvider,
};
use chrono::{DateTime, Utc};
use std::sync::Arc;
use std::time::{Duration, Instant};
use tracing::warn;

/// How long after an early refresh failed the next early one waits.
const EARLY_RETRY: Duration = Duration::from_secs(30 * 60);

impl AuthManager {
    pub(super) fn refresh_lock(&self, link_id: &str) -> Arc<tokio::sync::Mutex<()>> {
        let mut locks = self
            .refresh_locks
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        locks.entry(link_id.to_string()).or_default().clone()
    }

    /// `link`'s stored tokens. A keyring that did not answer is a
    /// passing failure, not a sign-out.
    pub(super) fn stored_tokens(&self, link: &LinkedAccount) -> Result<OAuthTokens, ProviderError> {
        let provider = link.provider;
        self.vault
            .read_tokens(link)
            .map_err(|e| {
                ProviderError::Unavailable(format!(
                    "Could not read the {} credentials ({e}); try again",
                    provider.label()
                ))
            })?
            .ok_or_else(|| {
                ProviderError::ReauthRequired(format!(
                    "{} credentials are missing; run `aura login {}`",
                    provider.label(),
                    provider.id()
                ))
            })
    }

    pub(super) async fn credential_for(
        &self,
        provider: ProviderKind,
    ) -> Result<InferenceCredential, ProviderError> {
        self.inference_credential_for(&self.owner(), provider, REFRESH_MARGIN_SECS)
            .await
    }

    /// What a `provider` credential looks like (its headers and system
    /// preamble) with an empty bearer: the template a cloud machine fills
    /// with its placeholder. `None` for non-plan providers.
    #[must_use]
    pub fn credential_shape(&self, provider: ProviderKind) -> Option<InferenceCredential> {
        let adapter = self.subscription(provider).ok()?;
        let tokens = aura_core_auth::OAuthTokens {
            access_token: String::new(),
            refresh_token: None,
            id_token: None,
            scope: String::new(),
            expires_at: Utc::now(),
            issued_at: None,
        };
        Some(adapter.credential(&tokens))
    }

    /// The plans `owner` has linked and can use (not waiting for a new
    /// sign-in, plan usage enabled), each once.
    #[must_use]
    pub fn linked_plans(&self, owner: &Owner) -> Vec<ProviderKind> {
        let mut plans: Vec<ProviderKind> = Vec::new();
        for link in self.plan_links(owner) {
            if !plans.contains(&link.provider) {
                plans.push(link.provider);
            }
        }
        plans
    }

    /// `owner`'s accounts of `provider` that [`Self::linked_plans`]
    /// counts, in the order they were linked.
    #[must_use]
    pub fn plan_accounts(&self, owner: &Owner, provider: ProviderKind) -> Vec<PlanAccount> {
        self.plan_links(owner)
            .iter()
            .filter(|link| link.provider == provider)
            .map(PlanAccount::from)
            .collect()
    }

    fn plan_links(&self, owner: &Owner) -> Vec<LinkedAccount> {
        self.vault
            .links_for(owner)
            .into_iter()
            .filter(|link| self.subscriptions.contains_key(&link.provider))
            .filter(|link| link.plan_enabled)
            .filter(|link| !matches!(link.status, LinkStatus::ReauthRequired { .. }))
            .collect()
    }

    /// `owner`'s credential for `provider` (its first usable account),
    /// refreshed when it expires within `margin_secs`. Any owner in the
    /// vault, not only the one signed in: the cloud hub keeps every
    /// placing user's tokens fresh. Refreshes run under the link's lock,
    /// so one refresh token is never spent twice.
    ///
    /// # Errors
    ///
    /// [`ProviderError::NotLinked`] when `owner` has no link to it;
    /// [`ProviderError::ReauthRequired`] when it needs a new sign-in.
    pub async fn inference_credential_for(
        &self,
        owner: &Owner,
        provider: ProviderKind,
        margin_secs: i64,
    ) -> Result<InferenceCredential, ProviderError> {
        let id = self.first_link(owner, provider)?;
        self.credential_when(owner, provider, &id, margin_secs, false)
            .await
    }

    /// [`Self::inference_credential_for`], also refreshed once half its
    /// token's lifetime is over: for tokens a cloud machine keeps using
    /// while no hub is up to refresh them. An early refresh that fails
    /// keeps the current token, and the next early one waits half an
    /// hour.
    ///
    /// # Errors
    ///
    /// As [`Self::inference_credential_for`].
    pub async fn inference_credential_ahead(
        &self,
        owner: &Owner,
        provider: ProviderKind,
        margin_secs: i64,
    ) -> Result<InferenceCredential, ProviderError> {
        let id = self.first_link(owner, provider)?;
        self.credential_when(owner, provider, &id, margin_secs, true)
            .await
    }

    /// [`Self::inference_credential_ahead`] for one account: the link
    /// `link_id` of `owner`'s to `provider`.
    ///
    /// # Errors
    ///
    /// As [`Self::inference_credential_for`].
    pub async fn account_credential_ahead(
        &self,
        owner: &Owner,
        provider: ProviderKind,
        link_id: &str,
        margin_secs: i64,
    ) -> Result<InferenceCredential, ProviderError> {
        self.credential_when(owner, provider, link_id, margin_secs, true)
            .await
    }

    fn first_link(&self, owner: &Owner, provider: ProviderKind) -> Result<String, ProviderError> {
        self.vault
            .link(owner, provider)
            .map(|link| link.id)
            .ok_or(ProviderError::NotLinked(provider))
    }

    pub(super) async fn credential_when(
        &self,
        owner: &Owner,
        provider: ProviderKind,
        link_id: &str,
        margin_secs: i64,
        early: bool,
    ) -> Result<InferenceCredential, ProviderError> {
        let adapter = self.subscription(provider)?;
        let lock = self.refresh_lock(link_id);
        let _guard = lock.lock().await;

        // Re-read under the lock: another task may have just refreshed.
        let link = self.usable_link(owner, provider, link_id)?;
        let tokens = self.stored_tokens(&link)?;
        let now = Utc::now();
        let early = early && self.may_refresh_early(&link.id);
        let due = |tokens: &OAuthTokens| {
            tokens.expires_within(now, margin_secs)
                || (early && tokens.half_used(now))
                || self.is_rejected(&link.id, tokens)
        };
        if !due(&tokens) {
            return Ok(adapter.credential(&tokens));
        }
        // Another process may be refreshing them now, or have refreshed
        // them since they were kept, spending the refresh token held
        // here: wait for its refresh, then read what it kept.
        let path = refresh_lock::lock_path(self.vault.root(), &link.id);
        let _held = match refresh_lock::lock(path, refresh_lock::REFRESH_LOCK_WAIT).await {
            Ok(held) => held,
            Err(why) if !tokens.expires_within(now, 0) => {
                warn!(provider = %provider, error = %why, "Could not take the refresh lock; using the unexpired token");
                return Ok(adapter.credential(&tokens));
            }
            Err(why) => return Err(ProviderError::Unavailable(why)),
        };
        self.vault.forget_tokens(&link);
        let link = self.usable_link(owner, provider, link_id)?;
        let tokens = self.stored_tokens(&link)?;
        if !due(&tokens) {
            return Ok(adapter.credential(&tokens));
        }
        if tokens.expires_within(now, margin_secs) || self.is_rejected(&link.id, &tokens) {
            return self
                .refresh_credential(adapter.as_ref(), link, &tokens, now)
                .await;
        }
        self.refresh_early(adapter.as_ref(), link, &tokens).await
    }

    /// The provider refused the access token `owner`'s `provider` link
    /// holds now, as revoked or invalid (a 401): refresh it on its next
    /// use instead of sending it again. A refresh that fails for good
    /// marks the link for a new sign-in, so the user is told plainly.
    pub fn reject_access_token(&self, owner: &Owner, provider: ProviderKind) {
        if let Some(link) = self.vault.link(owner, provider) {
            self.reject_link_token(&link);
        }
    }

    /// [`Self::reject_access_token`] for this manager's own user, on every
    /// plan account they have linked: for a refusal that doesn't say
    /// whose plan.
    pub fn reject_access_tokens(&self) {
        for link in self.links() {
            if link.provider.allows_several() {
                self.reject_link_token(&link);
            }
        }
    }

    fn reject_link_token(&self, link: &LinkedAccount) {
        let Ok(tokens) = self.stored_tokens(link) else {
            return;
        };
        warn!(provider = %link.provider, account = %link.label, "The provider refused the access token; it is refreshed on its next use");
        self.rejected
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .insert(link.id.clone(), token_hash(&tokens));
    }

    /// Whether `tokens` hold the access token refused for `link_id`.
    fn is_rejected(&self, link_id: &str, tokens: &OAuthTokens) -> bool {
        self.rejected
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .get(link_id)
            .is_some_and(|&hash| hash == token_hash(tokens))
    }

    fn may_refresh_early(&self, link_id: &str) -> bool {
        self.early_failed
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .get(link_id)
            .is_none_or(|at| at.elapsed() >= EARLY_RETRY)
    }

    /// Refresh `link`'s `tokens` before they need it. Any failure keeps
    /// them: they work for a while yet.
    async fn refresh_early(
        &self,
        adapter: &dyn SubscriptionProvider,
        link: LinkedAccount,
        tokens: &OAuthTokens,
    ) -> Result<InferenceCredential, ProviderError> {
        match adapter.refresh(&link, tokens).await {
            Ok(grant) => self.keep_grant(adapter, link, &grant),
            Err(e) => {
                warn!(provider = %link.provider, error = %e, "Early refresh failed; keeping the current token");
                self.early_failed
                    .lock()
                    .unwrap_or_else(std::sync::PoisonError::into_inner)
                    .insert(link.id, Instant::now());
                Ok(adapter.credential(tokens))
            }
        }
    }

    /// `owner`'s link `link_id` to `provider`, unless it needs a new
    /// sign-in or its plan does not allow usage here.
    fn usable_link(
        &self,
        owner: &Owner,
        provider: ProviderKind,
        link_id: &str,
    ) -> Result<LinkedAccount, ProviderError> {
        let link = self
            .vault
            .link_by_id(owner, link_id)
            .filter(|link| link.provider == provider)
            .ok_or(ProviderError::NotLinked(provider))?;
        if let LinkStatus::ReauthRequired { reason } = &link.status {
            return Err(ProviderError::ReauthRequired(reason.clone()));
        }
        if !link.plan_enabled {
            return Err(ProviderError::ReauthRequired(format!(
                "Your {} plan does not allow usage here; check your plan, then run `aura login {}`",
                provider.label(),
                provider.id()
            )));
        }
        Ok(link)
    }

    /// Refresh `link`'s expiring `tokens` and return the new credential;
    /// on a transient failure, the unexpired old one.
    async fn refresh_credential(
        &self,
        adapter: &dyn SubscriptionProvider,
        mut link: LinkedAccount,
        tokens: &OAuthTokens,
        now: DateTime<Utc>,
    ) -> Result<InferenceCredential, ProviderError> {
        let provider = link.provider;
        match adapter.refresh(&link, tokens).await {
            Ok(grant) => self.keep_grant(adapter, link, &grant),
            Err(ProviderError::ReauthRequired(reason)) => {
                link.status = LinkStatus::ReauthRequired {
                    reason: reason.clone(),
                };
                let _ = self.vault.update_link(&link);
                let _ = self.vault.clear_tokens(&link);
                Err(ProviderError::ReauthRequired(reason))
            }
            Err(e) if !tokens.expires_within(now, 0) => {
                warn!(provider = %provider, error = %e, "Refresh failed; using unexpired token");
                Ok(adapter.credential(tokens))
            }
            Err(e) => Err(e),
        }
    }

    /// Keep a refresh's `grant` for `link` and return its credential.
    fn keep_grant(
        &self,
        adapter: &dyn SubscriptionProvider,
        mut link: LinkedAccount,
        grant: &LinkGrant,
    ) -> Result<InferenceCredential, ProviderError> {
        // Persist the rotated refresh token before anything can use it.
        self.vault
            .save_tokens(&link, &grant.tokens)
            .map_err(ProviderError::from)?;
        link.expires_at = grant.tokens.expires_at;
        link.plan_enabled = grant.plan_enabled;
        link.token_tail = aura_core_auth::token_tail(&grant.tokens.access_token);
        self.vault.update_link(&link).map_err(ProviderError::from)?;
        if !grant.plan_enabled {
            return Err(ProviderError::ReauthRequired(format!(
                "{} plan usage is no longer enabled",
                link.provider.label()
            )));
        }
        Ok(adapter.credential(&grant.tokens))
    }
}

#[async_trait]
impl CredentialResolver for AuthManager {
    async fn inference_credential(
        &self,
        provider: ProviderKind,
    ) -> Result<InferenceCredential, ProviderError> {
        self.credential_for(provider).await
    }

    async fn accounts(&self, provider: ProviderKind) -> Vec<PlanAccount> {
        if !provider.allows_several() {
            return Vec::new();
        }
        self.plan_accounts(&self.owner(), provider)
    }

    async fn account_credential(
        &self,
        provider: ProviderKind,
        account: &str,
    ) -> Result<InferenceCredential, ProviderError> {
        self.credential_when(&self.owner(), provider, account, REFRESH_MARGIN_SECS, false)
            .await
    }

    fn refused(&self, account: &str) {
        if let Some(link) = self.vault.link_by_id(&self.owner(), account) {
            self.reject_link_token(&link);
        }
    }
}

/// A hash of `tokens`' access token, to know it again without keeping it.
fn token_hash(tokens: &OAuthTokens) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    tokens.access_token.hash(&mut hasher);
    hasher.finish()
}
