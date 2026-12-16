//! [`ApiKeys`] for [`BoxdProvider`] on boxd's home endpoint, and
//! [`BoxdKeyReach`], which acts with another key in the same settings.

use std::sync::Arc;

use async_trait::async_trait;
use aura_config::{BoxdApiKey, BoxdCredential, CloudConfig};

use super::{BoxdProvider, CALL_TIMEOUT};
use crate::api_keys::{ApiKeyInfo, ApiKeyKind, ApiKeys, KeyReach, MintedKey, NewApiKey};
use crate::error::CloudResult;
use crate::proto;
use crate::provider::VmProvider;

#[async_trait]
impl ApiKeys for BoxdProvider {
    async fn create_api_key(&self, request: &NewApiKey) -> CloudResult<MintedKey> {
        let message = proto::CreateApiKeyRequest {
            name: request.name.clone(),
            expires_in_secs: request.expires_in_secs,
            org: request.org.clone(),
            kind: request.kind.as_str().to_string(),
        };
        let answer = self
            .unary(
                "CreateApiKey",
                &self.home(),
                message,
                CALL_TIMEOUT,
                |mut c, r| async move { c.create_api_key(r).await },
            )
            .await?;
        Ok(MintedKey {
            id: answer.id,
            key: BoxdApiKey::new(answer.api_key),
            expires_at: answer.expires_at,
        })
    }

    async fn list_api_keys(&self) -> CloudResult<Vec<ApiKeyInfo>> {
        let answer = self
            .unary(
                "ListApiKeys",
                &self.home(),
                proto::ListApiKeysRequest {},
                CALL_TIMEOUT,
                |mut c, r| async move { c.list_api_keys(r).await },
            )
            .await?;
        Ok(answer
            .keys
            .into_iter()
            .map(|key| ApiKeyInfo {
                id: key.id,
                name: key.name,
                kind: ApiKeyKind::parse(&key.kind),
                mine: key.mine,
            })
            .collect())
    }

    async fn delete_api_key(&self, id: &str) -> CloudResult<()> {
        let message = proto::DeleteApiKeyRequest { id: id.to_string() };
        self.unary(
            "DeleteApiKey",
            &self.home(),
            message,
            CALL_TIMEOUT,
            |mut c, r| async move { c.delete_api_key(r).await },
        )
        .await
        .map(|_| ())
    }
}

/// Makes [`BoxdProvider`]s that act with a given key, in the org,
/// endpoint and region of `config`.
#[derive(Debug, Clone)]
pub struct BoxdKeyReach {
    config: CloudConfig,
}

impl BoxdKeyReach {
    /// Clients in `config`'s org, endpoint and region.
    #[must_use]
    pub const fn new(config: CloudConfig) -> Self {
        Self { config }
    }
}

impl KeyReach for BoxdKeyReach {
    fn with_key(&self, key: &BoxdApiKey) -> CloudResult<Arc<dyn VmProvider>> {
        let config = CloudConfig {
            credential: Some(BoxdCredential::ApiKey(key.clone())),
            ..self.config.clone()
        };
        Ok(Arc::new(BoxdProvider::from_config(&config)?))
    }
}
