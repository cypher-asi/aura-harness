//! Linking and unlinking subscription plans and refreshing their tiers.

use super::{refresh_lock, AuthManager, LinkMode, PendingLink, REFRESH_MARGIN_SECS};
use crate::error::AuthError;
use crate::identity::Identity;
use aura_auth_kit::{LoopbackListener, CALLBACK_TIMEOUT};
use aura_core_auth::{
    AuthError as ProviderError, LinkGrant, LinkStatus, LinkedAccount, Owner, ProviderKind,
    SubscriptionProvider,
};
use chrono::Utc;
use tracing::{info, warn};

impl AuthManager {
    /// Re-read each usable link's plan tier from its provider, so an
    /// upgrade or a link made before tiers were recorded shows up.
    /// Best-effort: links whose tier can't be read keep the stored one.
    pub async fn refresh_plan_tiers(&self) {
        let owner = self.owner();
        for link in self.links().into_iter().filter(LinkedAccount::usable) {
            let provider = link.provider;
            let Ok(adapter) = self.subscription(provider) else {
                continue;
            };
            let fresh = self
                .credential_when(&owner, provider, &link.id, REFRESH_MARGIN_SECS, false)
                .await;
            if fresh.is_err() {
                continue;
            }
            let Some(mut link) = self.vault.link_by_id(&owner, &link.id) else {
                continue;
            };
            let Some(tokens) = self.vault.tokens(&link) else {
                continue;
            };
            let tier = adapter.plan_tier(&tokens).await;
            if tier.is_some() && tier != link.plan {
                link.plan = tier;
                if let Err(e) = self.vault.update_link(&link) {
                    warn!(provider = %provider, error = %e, "Could not save plan tier");
                }
            }
        }
    }

    /// Start linking `provider` to the active identity. For a provider
    /// that [allows several](ProviderKind::allows_several) accounts, a
    /// sign-in to another account adds it; one to an account already
    /// linked signs that account in again.
    ///
    /// [`LinkMode::Browser`] uses the provider's loopback redirect when
    /// it has one; otherwise (or with [`LinkMode::Paste`]) the
    /// provider's manual-code page is used.
    ///
    /// # Errors
    ///
    /// Fails when the provider is unknown, supports neither redirect
    /// mode, or the callback listener cannot bind.
    pub async fn begin_link(
        &self,
        provider: ProviderKind,
        mode: LinkMode,
    ) -> Result<PendingLink, AuthError> {
        let adapter = self.subscription(provider)?;
        let owner = self.owner();
        let existing = self.vault.links_of(&owner, provider);
        let previous_client = existing
            .first()
            .map(|l| l.client_id.clone())
            .or_else(|| self.vault.issued_client(provider, &owner));
        let client_id = adapter.client_id(previous_client.as_deref());
        // Suggest the account that needs a new sign-in; with none, a
        // sign-in may be for another account, so suggest none.
        let login_hint = existing
            .iter()
            .find(|l| !l.usable())
            .or_else(|| existing.first().filter(|_| !provider.allows_several()))
            .map(|l| l.label.clone())
            .filter(|l| !l.is_empty());
        if mode == LinkMode::Paste && adapter.uses_device_code() {
            return self
                .begin_device(adapter.as_ref(), provider, owner, client_id, login_hint)
                .await;
        }
        let strategy = adapter.redirect();

        let (listener, request) = match (mode, strategy.loopback, strategy.manual) {
            (LinkMode::Browser, Some(loopback), _) | (LinkMode::Paste, Some(loopback), None) => {
                let mut request = aura_auth_kit::new_attempt(client_id, String::new(), login_hint);
                let origin = (provider == ProviderKind::Grok).then_some("https://accounts.x.ai");
                let listener =
                    LoopbackListener::bind_with_origin(loopback, request.state.clone(), origin)
                        .await?;
                request.redirect_uri = listener.redirect_uri().to_string();
                (Some(listener), request)
            }
            (_, _, Some(manual)) => (
                None,
                aura_auth_kit::new_attempt(client_id, manual.to_string(), login_hint),
            ),
            (_, None, None) => {
                return Err(ProviderError::Invalid(format!(
                    "{} has no supported sign-in redirect",
                    provider.label()
                ))
                .into())
            }
        };
        let url = adapter.authorization_url(&request)?;
        Ok(PendingLink {
            provider,
            owner,
            url,
            request,
            listener,
            device: None,
        })
    }

    /// Device-code paste: show a code and poll until the user approves it.
    async fn begin_device(
        &self,
        adapter: &dyn SubscriptionProvider,
        provider: ProviderKind,
        owner: Owner,
        client_id: String,
        login_hint: Option<String>,
    ) -> Result<PendingLink, AuthError> {
        let device = adapter.start_device(&client_id).await?;
        let request =
            aura_auth_kit::new_attempt(client_id, device.verification_url.clone(), login_hint);
        Ok(PendingLink {
            provider,
            owner,
            url: device.verification_url.clone(),
            request,
            listener: None,
            device: Some(device),
        })
    }

    /// Finish a sign-in started by [`Self::begin_link`], storing the
    /// link under the identity that started it.
    ///
    /// In paste mode, input the provider recognises as an API key (see
    /// [`SubscriptionProvider::is_api_key`]) is checked and stored as the
    /// credential instead of being exchanged as an authorization code.
    ///
    /// # Errors
    ///
    /// Fails on expiry, a declined or invalid callback, a failed code
    /// exchange, a rejected API key, or when the active identity changed
    /// mid-sign-in.
    pub async fn finish_link(
        &self,
        pending: PendingLink,
        pasted: Option<&str>,
    ) -> Result<LinkedAccount, AuthError> {
        let provider = pending.provider;
        let owner = pending.owner.clone();
        let adapter = self.subscription(provider)?;
        let api_key = pasted.filter(|p| pending.needs_paste() && adapter.is_api_key(p));
        let grant = match api_key {
            Some(key) => {
                self.ensure_owner(&owner)?;
                adapter.accept_api_key(key.trim()).await?
            }
            None => {
                self.exchange_code(adapter.as_ref(), pending, pasted)
                    .await?
            }
        };
        self.store_grant(adapter.as_ref(), provider, &owner, grant)
            .await
    }

    /// Link `provider` to the active identity with an API key, without
    /// a browser sign-in. Only providers that issue long-lived keys
    /// (OpenRouter) accept one.
    ///
    /// # Errors
    ///
    /// Fails when the provider is unknown or takes no API key, the key
    /// is malformed or rejected, or on storage failures.
    pub async fn link_api_key(
        &self,
        provider: ProviderKind,
        key: &str,
    ) -> Result<LinkedAccount, AuthError> {
        let adapter = self.subscription(provider)?;
        let owner = self.owner();
        let grant = adapter.accept_api_key(key.trim()).await?;
        self.store_grant(adapter.as_ref(), provider, &owner, grant)
            .await
    }

    /// Accept one browser redirect or manual code for the same PKCE attempt.
    /// Dropping the sender cancels the wait without exchanging a code.
    ///
    /// # Errors
    ///
    /// Fails on an invalid callback, timeout, exchange or storage failure.
    pub async fn finish_browser_with_paste(
        &self,
        mut pending: PendingLink,
        input: tokio::sync::oneshot::Receiver<String>,
    ) -> Result<Option<LinkedAccount>, AuthError> {
        let listener = pending
            .listener
            .take()
            .ok_or_else(|| ProviderError::Invalid("This sign-in has no browser callback".into()))?;
        let callback = tokio::select! {
            biased;
            code = input => {
                let Ok(code) = code else { return Ok(None) };
                aura_auth_kit::parse_pasted_code(&code, &pending.request.state)?
            }
            result = listener.wait(CALLBACK_TIMEOUT) => result?,
        };
        let adapter = self.subscription(pending.provider)?;
        let grant = self
            .exchange_callback(adapter.as_ref(), &pending, &callback)
            .await?;
        self.store_grant(adapter.as_ref(), pending.provider, &pending.owner, grant)
            .await
            .map(Some)
    }

    /// Wait for (or parse the pasted) authorization code and exchange it.
    pub(super) async fn exchange_code(
        &self,
        adapter: &dyn SubscriptionProvider,
        pending: PendingLink,
        pasted: Option<&str>,
    ) -> Result<LinkGrant, AuthError> {
        if let Some(device) = pending.device.clone() {
            return self.finish_device(adapter, &pending.owner, &device).await;
        }
        let mut pending = pending;
        let callback = match pending.listener.take() {
            Some(listener) => listener.wait(CALLBACK_TIMEOUT).await?,
            None => aura_auth_kit::parse_pasted_code(
                pasted.unwrap_or_default(),
                &pending.request.state,
            )?,
        };
        self.exchange_callback(adapter, &pending, &callback).await
    }

    async fn exchange_callback(
        &self,
        adapter: &dyn SubscriptionProvider,
        pending: &PendingLink,
        callback: &aura_core_auth::CallbackParams,
    ) -> Result<LinkGrant, AuthError> {
        self.ensure_owner(&pending.owner)?;
        match adapter.exchange(&pending.request, callback).await {
            Ok(grant) => Ok(grant),
            Err(e) => {
                let existing = self.vault.link(&pending.owner, pending.provider);
                if existing.is_none() {
                    if let Some(issued) = &callback.client_id {
                        self.vault.set_issued_client(
                            pending.provider,
                            &pending.owner,
                            Some(issued),
                        )?;
                    }
                }
                Err(e.into())
            }
        }
    }

    /// Poll a device-code sign-in until it is approved or the attempt expires.
    async fn finish_device(
        &self,
        adapter: &dyn SubscriptionProvider,
        owner: &Owner,
        device: &aura_core_auth::DeviceLogin,
    ) -> Result<LinkGrant, AuthError> {
        self.ensure_owner(owner)?;
        match tokio::time::timeout(CALLBACK_TIMEOUT, adapter.complete_device(device)).await {
            Ok(result) => result.map_err(Into::into),
            Err(_) => Err(ProviderError::Declined(
                "Sign-in expired before the code was approved; start again".into(),
            )
            .into()),
        }
    }

    /// Fails when the active identity is no longer `owner`.
    pub(super) fn ensure_owner(&self, owner: &Owner) -> Result<(), AuthError> {
        if self.owner() != *owner {
            return Err(ProviderError::Invalid(
                "The signed-in account changed during sign-in; start again".into(),
            )
            .into());
        }
        Ok(())
    }

    /// Store `grant` as `owner`'s link to `provider`. A link to the same
    /// account (any link, for a provider with one) is replaced, keeping
    /// its id and its details where the grant has none; another account
    /// is added after the others.
    pub(super) async fn store_grant(
        &self,
        adapter: &dyn SubscriptionProvider,
        provider: ProviderKind,
        owner: &Owner,
        grant: LinkGrant,
    ) -> Result<LinkedAccount, AuthError> {
        // A Grok grant without a verified subject must never match the first saved link.
        if provider == ProviderKind::Grok
            && grant.subject.as_deref().is_none_or(|s| s.trim().is_empty())
        {
            return Err(ProviderError::Malformed(
                "Grok did not identify this account. Try signing in again.".into(),
            )
            .into());
        }
        let existing =
            self.vault
                .links_of(owner, provider)
                .into_iter()
                .find(|l| match &grant.subject {
                    Some(subject) if provider.allows_several() => &l.subject == subject,
                    _ => true,
                });
        let now = Utc::now();
        let plan = adapter
            .plan_tier(&grant.tokens)
            .await
            .or_else(|| existing.as_ref().and_then(|l| l.plan.clone()));
        let link = LinkedAccount {
            id: existing
                .as_ref()
                .map_or_else(|| uuid::Uuid::new_v4().to_string(), |l| l.id.clone()),
            provider,
            owner: owner.clone(),
            subject: grant
                .subject
                .or_else(|| existing.as_ref().map(|l| l.subject.clone()))
                .unwrap_or_default(),
            label: grant
                .label
                .or_else(|| existing.as_ref().map(|l| l.label.clone()))
                .unwrap_or_default(),
            client_id: grant.client_id,
            plan_enabled: grant.plan_enabled,
            expires_at: grant.tokens.expires_at,
            created_at: now,
            status: LinkStatus::Active,
            plan,
            token_tail: aura_core_auth::token_tail(&grant.tokens.access_token),
        };
        self.vault.put_link(&link, &grant.tokens)?;
        self.note_renewal();
        self.vault.set_issued_client(provider, owner, None)?;
        info!(provider = %link.provider, owner = %link.owner, "Subscription linked");
        Ok(link)
    }

    /// Unlink an account of `provider` from the active identity, revoking
    /// remotely when supported: `account` (its email, link id or 1-based
    /// place among the provider's links) when given, else the only one.
    /// Returns the removed link; `None` when none matched.
    ///
    /// # Errors
    ///
    /// [`ProviderError::Invalid`] naming the accounts when several are
    /// linked and `account` is `None`; storage failures.
    pub async fn unlink(
        &self,
        provider: ProviderKind,
        account: Option<&str>,
    ) -> Result<Option<LinkedAccount>, AuthError> {
        let links = self.vault.links_of(&self.owner(), provider);
        let link = match account.map(str::trim) {
            Some(wanted) => pick_account(&links, wanted).cloned(),
            None if links.len() > 1 => {
                let labels: Vec<&str> = links.iter().map(|l| l.label.as_str()).collect();
                return Err(ProviderError::Invalid(format!(
                    "{} {} accounts are linked ({}); name the one to sign out after the plan, \
                     e.g. `logout {} {}`",
                    links.len(),
                    provider.label(),
                    labels.join(", "),
                    provider.id(),
                    labels[0],
                ))
                .into());
            }
            None => links.into_iter().next(),
        };
        let Some(link) = link else {
            return Ok(None);
        };
        // A refresh can outlive its caller. Serialize removal with the write
        // of any rotated grant, including refreshes in another Aura process.
        let path = refresh_lock::lock_path(self.vault.root(), &link.id);
        let _held = refresh_lock::lock(path, refresh_lock::REFRESH_LOCK_WAIT)
            .await
            .map_err(ProviderError::Unavailable)?;
        let Some(link) = self
            .vault
            .link_by_id(&link.owner, &link.id)
            .filter(|current| {
                current.provider == provider && current.created_at == link.created_at
            })
        else {
            return Ok(None);
        };
        self.vault.forget_tokens(&link);
        if let (Ok(adapter), Some(tokens)) = (self.subscription(provider), self.vault.tokens(&link))
        {
            adapter.revoke(&link, &tokens).await;
        }
        self.vault.remove_link(&link)?;
        Ok(Some(link))
    }

    /// Move links made while signed out onto the signed-in ZID user.
    ///
    /// # Errors
    ///
    /// Fails when not signed in to ZID, or on storage failures.
    pub fn move_local_links_to_zid(&self) -> Result<usize, AuthError> {
        let Identity::Zid(session) = self.identity() else {
            return Err(ProviderError::Invalid("Sign in to ZID first: `aura login`".into()).into());
        };
        self.vault.move_links(&Owner::Local, &session.owner())
    }
}

/// The link in `links` that `wanted` names: its id, its email (any case)
/// or its 1-based place.
fn pick_account<'a>(links: &'a [LinkedAccount], wanted: &str) -> Option<&'a LinkedAccount> {
    links
        .iter()
        .find(|l| l.id == wanted)
        .or_else(|| links.iter().find(|l| l.label.eq_ignore_ascii_case(wanted)))
        .or_else(|| {
            let place: usize = wanted.parse().ok()?;
            links.get(place.checked_sub(1)?)
        })
}
