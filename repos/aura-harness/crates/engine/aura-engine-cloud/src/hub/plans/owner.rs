//! A cloud hub reads only its verified owner's plan links. The caller
//! supplies the grant identity, never an identity from a member request.
//! AuthManager owns token rotation and persistence; this adapter retains
//! neither tokens nor an ambient desktop session. On loss of authority
//! return absence, not an error: PlanSync replaces that slot with UNLINKED
//! on this pass rather than keeping a previously published bearer.

use super::{account_id_header, VaultPlans};
use crate::plans::PlanCredentials;
use async_trait::async_trait;
use aura_auth::AuthManager;
use aura_core_auth::{InferenceCredential, LinkedAccount, Owner, PlanAccount, ProviderKind};
use chrono::Utc;
use std::sync::Arc;

struct OwnerPlans {
    auth: Arc<AuthManager>,
    owner: Owner,
}

impl VaultPlans {
    /// A cloud hub's plan source for `set_plan_credentials`. Supply the
    /// verified hub grant's owner and the hub's own provisioned vault.
    /// A local or empty identity authorizes nothing, even on a local vault.
    #[must_use]
    pub fn for_owner(auth: Arc<AuthManager>, owner: Owner) -> Arc<dyn PlanCredentials> {
        Arc::new(OwnerPlans { auth, owner })
    }
}

impl OwnerPlans {
    fn allows(&self, owner: &Owner) -> bool {
        owner == &self.owner
            && matches!(owner, Owner::Zid { user_id } if !user_id.trim().is_empty())
    }

    fn link(
        &self,
        owner: &Owner,
        kind: ProviderKind,
        account: Option<&str>,
    ) -> Option<LinkedAccount> {
        if !self.allows(owner) || crate::plans::plan_host(kind).is_none() {
            return None;
        }
        let vault = self.auth.vault();
        match account {
            Some(id) => vault.link_by_id(owner, id),
            None => vault.link(owner, kind),
        }
        .filter(|link| link.provider == kind && link.usable())
    }
}

#[async_trait]
impl PlanCredentials for OwnerPlans {
    async fn credential(
        &self,
        owner: &Owner,
        kind: ProviderKind,
        margin_secs: i64,
    ) -> Result<Option<InferenceCredential>, String> {
        let Some(link) = self.link(owner, kind, None) else {
            return Ok(None);
        };
        self.account_credential(owner, kind, &link.id, margin_secs)
            .await
    }

    async fn account_credential(
        &self,
        owner: &Owner,
        kind: ProviderKind,
        account: &str,
        margin_secs: i64,
    ) -> Result<Option<InferenceCredential>, String> {
        let Some(before) = self.link(owner, kind, Some(account)) else {
            return Ok(None);
        };
        let result = self
            .auth
            .account_credential_ahead(owner, kind, account, margin_secs.max(0))
            .await;
        // Refresh can race unlink or return an already expired grant. Never
        // publish the old account's result under a replacement link.
        let Some(after) = self.link(owner, kind, Some(account)) else {
            return Ok(None);
        };
        if before.subject != after.subject || after.expires_at <= Utc::now() {
            return Ok(None);
        }
        match result {
            Ok(value) if value.provider == kind && !value.bearer.is_empty() => Ok(Some(value)),
            Ok(_)
            | Err(
                aura_core_auth::AuthError::NotLinked(_)
                | aura_core_auth::AuthError::ReauthRequired(_),
            ) => Ok(None),
            Err(_) => Err(format!(
                "{} plan credentials temporarily unavailable",
                kind.label()
            )),
        }
    }

    fn linked(&self, owner: &Owner) -> Vec<ProviderKind> {
        if !self.allows(owner) {
            return Vec::new();
        }
        self.auth.linked_plans(owner)
    }

    fn shape(&self, kind: ProviderKind) -> Option<InferenceCredential> {
        self.auth.credential_shape(kind)
    }

    fn accounts(&self, owner: &Owner, kind: ProviderKind) -> Vec<PlanAccount> {
        if !self.allows(owner) || !kind.allows_several() {
            return Vec::new();
        }
        self.auth.plan_accounts(owner, kind)
    }

    fn owner_headers(&self, owner: &Owner, kind: ProviderKind) -> Vec<(String, String)> {
        if kind != ProviderKind::Chatgpt {
            return Vec::new();
        }
        account_id_header(self.link(owner, kind, None))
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
        account_id_header(self.link(owner, kind, Some(account)))
    }
}

#[cfg(test)]
mod tests;
