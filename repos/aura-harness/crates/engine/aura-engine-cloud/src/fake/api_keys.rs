//! [`ApiKeys`] and [`KeyReach`] for [`FakeProvider`]: keys kept in a
//! map, and a handle per key that reaches what boxd lets that key's kind
//! reach.

use std::sync::Arc;

use async_trait::async_trait;
use aura_config::BoxdApiKey;

use super::FakeProvider;
use crate::api_keys::{ApiKeyInfo, ApiKeyKind, ApiKeys, KeyReach, MintedKey, NewApiKey};
use crate::error::{CloudError, CloudResult};
use crate::provider::VmProvider;

/// A key the fake keeps.
#[derive(Debug, Clone)]
pub(super) struct FakeKey {
    name: String,
    raw: String,
    kind: ApiKeyKind,
    expires_in_secs: u64,
    /// Whether the fake's own caller made it (else someone else in the
    /// org did).
    mine: bool,
}

impl FakeProvider {
    /// Add a key as if minted elsewhere (by hand in boxd's console, or by
    /// another member when `mine` is false); its raw value.
    pub fn add_api_key(&self, name: &str, kind: ApiKeyKind, mine: bool) -> String {
        let mut state = self.state.lock();
        state.next_id += 1;
        let id = format!("key-{}", state.next_id);
        let raw = format!("bxd_fake_{}_{id}", kind.as_str());
        state.api_keys.insert(
            id,
            FakeKey {
                name: name.to_string(),
                raw: raw.clone(),
                kind,
                expires_in_secs: 0,
                mine,
            },
        );
        raw
    }

    /// Mint `member` keys whatever kind is asked for, as a boxd that
    /// ignored the kind would: the fence check must catch it.
    pub fn mint_member_keys(&self, on: bool) {
        self.state.lock().mint_member_keys = on;
    }

    /// Every key kept, as `(name, kind, expires_in_secs)`, by id.
    #[must_use]
    pub fn api_keys(&self) -> Vec<(String, String, ApiKeyKind, u64)> {
        self.state
            .lock()
            .api_keys
            .iter()
            .map(|(id, key)| (id.clone(), key.name.clone(), key.kind, key.expires_in_secs))
            .collect()
    }

    /// A handle on the same machines acting with `raw`: an `org`-kind
    /// key's reaches only shared machines. A key the fake doesn't know
    /// acts as a `member` key, so a fence check with it fails closed.
    #[must_use]
    pub fn with_raw_key(&self, raw: &str) -> Self {
        let kind = self
            .state
            .lock()
            .api_keys
            .values()
            .find(|key| key.raw == raw)
            .map_or(ApiKeyKind::Member, |key| key.kind);
        Self {
            org_key: kind == ApiKeyKind::Org,
            ..self.clone()
        }
    }
}

#[async_trait]
impl ApiKeys for FakeProvider {
    async fn create_api_key(&self, request: &NewApiKey) -> CloudResult<MintedKey> {
        self.log(format!(
            "CreateApiKey({}, {})",
            request.name,
            request.kind.as_str()
        ));
        if self.refuses("CreateApiKey") {
            return Err(CloudError::Rpc {
                op: "CreateApiKey",
                code: "PermissionDenied".into(),
                message: "an API key can't create API keys".into(),
            });
        }
        let kind = if self.state.lock().mint_member_keys {
            ApiKeyKind::Member
        } else {
            request.kind
        };
        let raw = self.add_api_key(&request.name, kind, true);
        let mut state = self.state.lock();
        let (id, key) = state
            .api_keys
            .iter_mut()
            .find(|(_, key)| key.raw == raw)
            .ok_or_else(|| CloudError::Auth("the fake lost a key it made".into()))?;
        key.expires_in_secs = request.expires_in_secs;
        Ok(MintedKey {
            id: id.clone(),
            key: BoxdApiKey::new(raw),
            expires_at: 0,
        })
    }

    async fn list_api_keys(&self) -> CloudResult<Vec<ApiKeyInfo>> {
        self.log("ListApiKeys".to_string());
        Ok(self
            .state
            .lock()
            .api_keys
            .iter()
            .map(|(id, key)| ApiKeyInfo {
                id: id.clone(),
                name: key.name.clone(),
                kind: key.kind,
                mine: key.mine,
            })
            .collect())
    }

    async fn delete_api_key(&self, id: &str) -> CloudResult<()> {
        self.log(format!("DeleteApiKey({id})"));
        if self.refuses("DeleteApiKey") {
            return Err(CloudError::Rpc {
                op: "DeleteApiKey",
                code: "Unavailable".into(),
                message: "boxd is down".into(),
            });
        }
        self.state.lock().api_keys.remove(id);
        Ok(())
    }
}

impl KeyReach for FakeProvider {
    fn with_key(&self, key: &BoxdApiKey) -> CloudResult<Arc<dyn VmProvider>> {
        Ok(Arc::new(self.with_raw_key(key.expose())))
    }
}
