//! Where [`super::PlanSync`] reads its owners' plan credentials.

use async_trait::async_trait;
use aura_core_auth::{InferenceCredential, Owner, PlanAccount, ProviderKind};

/// Where the hub reads its users' plan credentials. The app implements
/// it over its credential vault; a web service over its users' store.
#[async_trait]
pub trait PlanCredentials: Send + Sync {
    /// `owner`'s `kind` credential, refreshed once half its lifetime is
    /// over (a machine keeps its token while no hub runs) and always when
    /// it expires within `margin_secs`; `Ok(None)` when `owner` has not
    /// linked it.
    ///
    /// # Errors
    ///
    /// When the link needs a new sign-in or the refresh failed.
    async fn credential(
        &self,
        owner: &Owner,
        kind: ProviderKind,
        margin_secs: i64,
    ) -> Result<Option<InferenceCredential>, String>;

    /// The plans `owner` has linked and can use.
    fn linked(&self, owner: &Owner) -> Vec<ProviderKind>;

    /// The headers and preamble `kind` requests need (bearer empty).
    fn shape(&self, kind: ProviderKind) -> Option<InferenceCredential>;

    /// Headers that belong to this owner's link, on top of [`Self::shape`].
    /// ChatGPT's account id is per user, so it cannot live on the shape.
    fn owner_headers(&self, _owner: &Owner, _kind: ProviderKind) -> Vec<(String, String)> {
        Vec::new()
    }

    /// `owner`'s usable accounts of `kind`, in the order their secrets
    /// take them, for a plan that may have several; empty when the plan
    /// has the one credential of [`Self::credential`].
    fn accounts(&self, _owner: &Owner, _kind: ProviderKind) -> Vec<PlanAccount> {
        Vec::new()
    }

    /// [`Self::credential`] of `owner`'s `account` (its link id) of `kind`.
    ///
    /// # Errors
    ///
    /// As [`Self::credential`].
    async fn account_credential(
        &self,
        owner: &Owner,
        kind: ProviderKind,
        _account: &str,
        margin_secs: i64,
    ) -> Result<Option<InferenceCredential>, String> {
        self.credential(owner, kind, margin_secs).await
    }

    /// [`Self::owner_headers`] of `owner`'s `account` of `kind`.
    fn account_headers(
        &self,
        owner: &Owner,
        kind: ProviderKind,
        _account: &str,
    ) -> Vec<(String, String)> {
        self.owner_headers(owner, kind)
    }
}
