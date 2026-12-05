//! Asking the provider whether each plan account's token works, for the
//! sign-in fix: unlike [`AuthManager::recheck_access_tokens`], which
//! counts, this names each account, so the fix can say which ones only a
//! new sign-in helps.

use super::super::{AuthManager, REFRESH_MARGIN_SECS};
use aura_core_auth::{AuthError as ProviderError, LinkedAccount, OAuthTokens, Owner, ProviderKind};

/// How a plan account's token stands with its provider.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AccountState {
    /// The provider takes its token
    Works,
    /// The provider refused its token, and took the refreshed one
    Refreshed,
    /// It needs a new sign-in, as the reason says
    NeedsSignIn(String),
    /// The provider couldn't be asked, as the reason says
    Unchecked(String),
}

/// One plan account and how its token stands ([`AuthManager::check_plan_accounts`]).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AccountCheck {
    /// The plan
    pub provider: ProviderKind,
    /// The account, as the user knows it (its email)
    pub label: String,
    /// How its token stands
    pub state: AccountState,
}

impl AuthManager {
    /// Ask each plan account of the active identity whether its provider
    /// takes its token now; one it refuses is refreshed and asked again.
    /// Spends no usage. In the order the accounts were linked.
    pub async fn check_plan_accounts(&self) -> Vec<AccountCheck> {
        let owner = self.owner();
        let mut checks = Vec::new();
        for link in self.links() {
            if !link.provider.allows_several() || !self.subscriptions.contains_key(&link.provider) {
                continue;
            }
            let state = self.check_account(&owner, &link).await;
            checks.push(AccountCheck {
                provider: link.provider,
                label: link.label.clone(),
                state,
            });
        }
        checks
    }

    async fn check_account(&self, owner: &Owner, link: &LinkedAccount) -> AccountState {
        let provider = link.provider;
        let Ok(adapter) = self.subscription(provider).cloned() else {
            return AccountState::Unchecked(format!("{} isn't signed in here", provider.label()));
        };
        let unsaid = || {
            AccountState::Unchecked(format!(
                "{} didn't say whether it takes it",
                provider.label()
            ))
        };
        let tokens = match self.current_tokens(owner, link).await {
            Ok(tokens) => tokens,
            Err(state) => return state,
        };
        match adapter.token_works(&tokens).await {
            Some(true) => return AccountState::Works,
            Some(false) => self.reject_bearer(link, &tokens.access_token),
            None => return unsaid(),
        }
        let renewed = match self.current_tokens(owner, link).await {
            Ok(renewed) => renewed,
            Err(state) => return state,
        };
        let refused = AccountState::NeedsSignIn(format!(
            "{} refused its token even after a refresh; run `/login {}` for {}",
            provider.label(),
            provider.id(),
            link.label
        ));
        if renewed.access_token == tokens.access_token {
            return refused;
        }
        match adapter.token_works(&renewed).await {
            Some(true) => AccountState::Refreshed,
            Some(false) => refused,
            None => unsaid(),
        }
    }

    /// `link`'s tokens as a credential read leaves them: refreshed when
    /// due or refused.
    async fn current_tokens(
        &self,
        owner: &Owner,
        link: &LinkedAccount,
    ) -> Result<OAuthTokens, AccountState> {
        let read = self
            .credential_when(owner, link.provider, &link.id, REFRESH_MARGIN_SECS, false)
            .await;
        match read {
            Ok(_) => {}
            Err(ProviderError::ReauthRequired(why)) => return Err(AccountState::NeedsSignIn(why)),
            Err(e) => return Err(AccountState::Unchecked(e.to_string())),
        }
        let link = self
            .vault
            .link_by_id(owner, &link.id)
            .unwrap_or_else(|| link.clone());
        self.stored_tokens(&link)
            .map_err(|e| AccountState::Unchecked(e.to_string()))
    }
}
