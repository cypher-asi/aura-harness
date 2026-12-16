//! The app's [`PlanCredentials`]: users' plans from the credential
//! vault, for the cloud hub's plan secrets.

use std::sync::Arc;

use crate::plans::PlanCredentials;
use async_trait::async_trait;
use aura_auth::AuthManager;
use aura_core_auth::{
    AuthError, InferenceCredential, LinkedAccount, Owner, PlanAccount, ProviderKind,
    CHATGPT_ACCOUNT_HEADER,
};

/// Plan credentials from the vault, for any user who has linked plans
/// here (not only the one signed in).
pub struct VaultPlans(pub Arc<AuthManager>);

#[async_trait]
impl PlanCredentials for VaultPlans {
    async fn credential(
        &self,
        owner: &Owner,
        kind: ProviderKind,
        margin_secs: i64,
    ) -> Result<Option<InferenceCredential>, String> {
        match self
            .0
            .inference_credential_ahead(owner, kind, margin_secs)
            .await
        {
            Ok(credential) => Ok(Some(credential)),
            Err(AuthError::NotLinked(_)) => Ok(None),
            Err(err) => Err(err.to_string()),
        }
    }

    fn linked(&self, owner: &Owner) -> Vec<ProviderKind> {
        self.0.linked_plans(owner)
    }

    fn shape(&self, kind: ProviderKind) -> Option<InferenceCredential> {
        self.0.credential_shape(kind)
    }

    fn owner_headers(&self, owner: &Owner, kind: ProviderKind) -> Vec<(String, String)> {
        if kind != ProviderKind::Chatgpt {
            return Vec::new();
        }
        account_id_header(self.0.vault().link(owner, kind))
    }

    fn accounts(&self, owner: &Owner, kind: ProviderKind) -> Vec<PlanAccount> {
        if !kind.allows_several() {
            return Vec::new();
        }
        self.0.plan_accounts(owner, kind)
    }

    async fn account_credential(
        &self,
        owner: &Owner,
        kind: ProviderKind,
        account: &str,
        margin_secs: i64,
    ) -> Result<Option<InferenceCredential>, String> {
        match self
            .0
            .account_credential_ahead(owner, kind, account, margin_secs)
            .await
        {
            Ok(credential) => Ok(Some(credential)),
            Err(AuthError::NotLinked(_)) => Ok(None),
            Err(err) => Err(err.to_string()),
        }
    }

    fn account_headers(
        &self,
        owner: &Owner,
        kind: ProviderKind,
        account: &str,
    ) -> Vec<(String, String)> {
        if kind != ProviderKind::Chatgpt {
            return Vec::new();
        }
        account_id_header(self.0.vault().link_by_id(owner, account))
    }
}

/// ChatGPT's account id header, from the subject of the `link` it names.
fn account_id_header(link: Option<LinkedAccount>) -> Vec<(String, String)> {
    let subject = link
        .map(|link| link.subject)
        .filter(|subject| !subject.is_empty());
    subject
        .map(|id| vec![(CHATGPT_ACCOUNT_HEADER.to_string(), id)])
        .unwrap_or_default()
}

mod owner;
