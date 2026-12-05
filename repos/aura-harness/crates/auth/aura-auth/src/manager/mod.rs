//! [`AuthManager`]: composes identity and subscription providers with the vault.

use crate::error::AuthError;
use crate::identity::{Identity, ZosAccount};
use crate::vault::Vault;
use aura_auth_kit::LoopbackListener;
use aura_core_auth::{
    AuthError as ProviderError, AuthorizationRequest, DeviceLogin, IdentityProvider, LinkedAccount,
    Owner, PlanAccount, ProviderKind, StoredSession, SubscriptionProvider,
};
use std::collections::{BTreeMap, HashMap};
use std::sync::{Arc, Mutex};
use std::time::Instant;

/// Refresh access tokens this close to expiry.
const REFRESH_MARGIN_SECS: i64 = 60;

/// How a subscription sign-in returns its code.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LinkMode {
    /// Browser redirects to a local callback listener.
    Browser,
    /// Headless sign-in. Most providers show a code to paste; a provider
    /// with device-code sign-in shows a code and is polled instead.
    Paste,
}

/// An in-progress subscription sign-in.
pub struct PendingLink {
    provider: ProviderKind,
    owner: Owner,
    url: String,
    request: AuthorizationRequest,
    listener: Option<LoopbackListener>,
    /// Set when paste mode is a device code the manager polls.
    device: Option<DeviceLogin>,
}

impl PendingLink {
    /// Provider being linked.
    #[must_use]
    pub fn provider(&self) -> ProviderKind {
        self.provider
    }

    /// URL the user must open.
    #[must_use]
    pub fn url(&self) -> &str {
        &self.url
    }

    /// Whether [`AuthManager::finish_link`] needs pasted input.
    #[must_use]
    pub fn needs_paste(&self) -> bool {
        self.listener.is_none() && self.device.is_none()
    }

    /// Code the user types on the device page, when this is a device sign-in.
    #[must_use]
    pub fn user_code(&self) -> Option<&str> {
        self.device.as_ref().map(|login| login.user_code.as_str())
    }
}

/// Caveat to show before linking `provider`, if any.
#[must_use]
pub fn sign_in_notice(provider: ProviderKind) -> Option<&'static str> {
    match provider {
        ProviderKind::Claude => Some(aura_auth_claude::TERMS_NOTICE),
        ProviderKind::Chatgpt => Some(aura_auth_chatgpt::TERMS_NOTICE),
        _ => None,
    }
}

/// Snapshot of what the active identity can use, for UI gating.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct AuthSummary {
    /// zOS display name when signed in.
    pub zos_user: Option<String>,
    /// The zOS session's zID, user id and sign-in time. `None` when
    /// signed out, and when a sign-in has no stored session (a router
    /// token from the environment).
    pub zos_account: Option<ZosAccount>,
    /// Subscription providers with a usable link, each once.
    pub subscriptions: Vec<ProviderKind>,
    /// Display names of those providers' plans, e.g. `Claude Max 20x`,
    /// or `Claude ×2` for two accounts.
    pub plan_names: Vec<String>,
    /// The usable accounts of the plans that may have several (Claude
    /// and ChatGPT), in link order.
    pub accounts: Vec<PlanAccount>,
    /// Every link of the active identity, usable or not, in link order,
    /// for the pages that show each plan's details. Holds no token: only
    /// its non-secret [`LinkedAccount::token_tail`].
    pub links: Vec<LinkedAccount>,
}

impl AuthSummary {
    /// Whether `provider` can serve requests.
    #[must_use]
    pub fn can_use(&self, provider: ProviderKind) -> bool {
        match provider {
            ProviderKind::Local => true,
            ProviderKind::Zos => self.zos_user.is_some(),
            other => self.subscriptions.contains(&other),
        }
    }
}

/// Short plan label for the UI badge of one provider's usable `links`.
/// OpenRouter's tier (`free`, `credits`, `$N left`) is billing detail
/// rather than a plan, so the badge shows just the provider name. Several
/// accounts show their count, with the tier when they share one.
fn badge_name(links: &[&LinkedAccount]) -> String {
    let name = |link: &LinkedAccount| match link.provider {
        ProviderKind::OpenRouter => link.provider.label().to_string(),
        _ => link.plan_name(),
    };
    let first = name(links[0]);
    if links.len() == 1 {
        return first;
    }
    let shared = links.iter().all(|l| name(l) == first);
    let base = if shared {
        first
    } else {
        links[0].provider.label().to_string()
    };
    format!("{base} ×{}", links.len())
}

/// Registry of auth providers plus persistent state.
///
/// Implements [`CredentialResolver`] so model providers can fetch
/// fresh subscription credentials per request.
pub struct AuthManager {
    vault: Vault,
    zos: Arc<dyn IdentityProvider>,
    subscriptions: BTreeMap<ProviderKind, Arc<dyn SubscriptionProvider>>,
    refresh_locks: Mutex<HashMap<String, Arc<tokio::sync::Mutex<()>>>>,
    /// When each link's last early refresh failed.
    early_failed: Mutex<HashMap<String, Instant>>,
    /// The access token a provider refused (as revoked) for each link, by
    /// hash: refreshed on its next use rather than sent again.
    rejected: Mutex<HashMap<String, u64>>,
    /// Counts the tokens this manager got (refreshes and sign-ins), for
    /// whoever passes them on ([`Self::renewals`]).
    renewals: tokio::sync::watch::Sender<u64>,
    /// The last recheck of the plan tokens and when it ran; held while
    /// one runs, so a burst of refusals costs one.
    last_recheck: tokio::sync::Mutex<Option<(Instant, Recheck)>>,
}

impl AuthManager {
    /// Production manager: `~/.aura` vault, zOS, ChatGPT, Claude and
    /// OpenRouter.
    ///
    /// # Errors
    ///
    /// Fails when the home directory or HTTP client is unavailable.
    pub fn new() -> Result<Self, AuthError> {
        let vault = Vault::default_location()?;
        Ok(
            Self::with_identity(vault, Arc::new(aura_auth_zos::ZosIdentity::new()?))
                .with_subscription(Arc::new(aura_auth_chatgpt::ChatgptProvider::new()))
                .with_subscription(Arc::new(aura_auth_claude::ClaudeProvider::new()))
                .with_subscription(Arc::new(aura_auth_openrouter::OpenRouterProvider::new())),
        )
    }

    /// Manager with an explicit vault and zOS provider and no
    /// subscriptions; add them with [`Self::with_subscription`].
    #[must_use]
    pub fn with_identity(vault: Vault, zos: Arc<dyn IdentityProvider>) -> Self {
        Self {
            vault,
            zos,
            subscriptions: BTreeMap::new(),
            refresh_locks: Mutex::new(HashMap::new()),
            early_failed: Mutex::new(HashMap::new()),
            rejected: Mutex::new(HashMap::new()),
            renewals: tokio::sync::watch::Sender::new(0),
            last_recheck: tokio::sync::Mutex::new(None),
        }
    }

    /// Register a subscription provider, replacing any of the same kind.
    #[must_use]
    pub fn with_subscription(mut self, provider: Arc<dyn SubscriptionProvider>) -> Self {
        self.subscriptions.insert(provider.kind(), provider);
        self
    }

    /// Underlying storage.
    #[must_use]
    pub fn vault(&self) -> &Vault {
        &self.vault
    }

    /// Registered subscription providers, in display order.
    #[must_use]
    pub fn subscription_kinds(&self) -> Vec<ProviderKind> {
        self.subscriptions.keys().copied().collect()
    }

    fn subscription(
        &self,
        kind: ProviderKind,
    ) -> Result<&Arc<dyn SubscriptionProvider>, ProviderError> {
        self.subscriptions.get(&kind).ok_or_else(|| {
            ProviderError::Invalid(format!("{} is not a subscription provider", kind.label()))
        })
    }

    // ---- identity --------------------------------------------------------

    /// The active identity.
    #[must_use]
    pub fn identity(&self) -> Identity {
        self.vault
            .zos_session()
            .map_or(Identity::Local, Identity::Zos)
    }

    /// Owner of links for the active identity.
    #[must_use]
    pub fn owner(&self) -> Owner {
        self.identity().owner()
    }

    /// Sign in to zOS. Links made while local stay local until moved
    /// with [`Self::move_local_links_to_zos`].
    ///
    /// # Errors
    ///
    /// Propagates provider and storage failures.
    pub async fn login_zos(&self, email: &str, password: &str) -> Result<StoredSession, AuthError> {
        let session = self.zos.login(email, password).await?;
        self.vault.save_zos_session(&session)?;
        Ok(session)
    }

    /// Sign out of zOS. The user's links are kept but hidden until the
    /// same user signs in again. Returns the previous session.
    ///
    /// # Errors
    ///
    /// Propagates storage failures.
    pub async fn logout_zos(&self) -> Result<Option<StoredSession>, AuthError> {
        let session = self.vault.zos_session();
        if let Some(session) = &session {
            self.zos.logout(session).await;
        }
        self.vault.clear_zos_session()?;
        Ok(session)
    }

    // ---- subscriptions ---------------------------------------------------

    /// Links owned by the active identity.
    #[must_use]
    pub fn links(&self) -> Vec<LinkedAccount> {
        self.vault.links_for(&self.owner())
    }

    /// The active identity's first usable link to `provider`, else its
    /// first link.
    #[must_use]
    pub fn link(&self, provider: ProviderKind) -> Option<LinkedAccount> {
        self.vault.link(&self.owner(), provider)
    }

    /// The active identity's links to `provider`, in the order they were
    /// linked.
    #[must_use]
    pub fn links_of(&self, provider: ProviderKind) -> Vec<LinkedAccount> {
        self.vault.links_of(&self.owner(), provider)
    }

    /// What the active identity can use right now.
    #[must_use]
    pub fn summary(&self) -> AuthSummary {
        let identity = self.identity();
        let links = self.vault.links_for(&identity.owner());
        let usable: Vec<LinkedAccount> =
            links.iter().filter(|link| link.usable()).cloned().collect();
        let mut subscriptions: Vec<ProviderKind> = Vec::new();
        for link in &usable {
            if !subscriptions.contains(&link.provider) {
                subscriptions.push(link.provider);
            }
        }
        let plan_names = subscriptions
            .iter()
            .map(|provider| {
                let links: Vec<&LinkedAccount> =
                    usable.iter().filter(|l| l.provider == *provider).collect();
                badge_name(&links)
            })
            .collect();
        let accounts = usable
            .iter()
            .filter(|link| link.provider.allows_several())
            .map(PlanAccount::from)
            .collect();
        AuthSummary {
            zos_user: identity.display_name().map(str::to_owned),
            zos_account: identity.zos_account(),
            subscriptions,
            plan_names,
            accounts,
            links,
        }
    }
}

mod credentials;
mod linking;
mod recheck;
mod refresh_lock;
mod renewal;

pub use recheck::Recheck;

pub use credentials::{AccountCheck, AccountState};

#[cfg(test)]
mod tests;
