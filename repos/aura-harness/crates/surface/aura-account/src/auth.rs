//! Validate ZOS access tokens server-side. Cache only fingerprints of
//! successful owner checks so token streams do not call ZOS per delta.
use async_trait::async_trait;
use aura_auth_zos::{ZosClient, ZosError};
use axum::http::StatusCode;
use std::{
    collections::HashMap,
    sync::Mutex,
    time::{Duration, Instant},
};

#[async_trait]
pub(super) trait Identity: Send + Sync {
    async fn user(&self, token: &str) -> Result<String, StatusCode>;
}

#[async_trait]
impl Identity for ZosClient {
    async fn user(&self, token: &str) -> Result<String, StatusCode> {
        self.account_id(token).await.map_err(|e| match e {
            ZosError::Api {
                status: 401 | 403, ..
            } => StatusCode::UNAUTHORIZED,
            _ => StatusCode::BAD_GATEWAY,
        })
    }
}

pub(super) struct Owner {
    id: String,
    identity: Box<dyn Identity>,
    sessions: Mutex<HashMap<blake3::Hash, Instant>>,
}

impl Owner {
    pub fn new(id: String, identity: Box<dyn Identity>) -> Self {
        Self {
            id,
            identity,
            sessions: Mutex::default(),
        }
    }
    pub async fn check(&self, token: &str) -> Result<(), StatusCode> {
        let fingerprint = blake3::hash(token.as_bytes());
        if self
            .sessions
            .lock()
            .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?
            .get(&fingerprint)
            .is_some_and(|time| time.elapsed() < Duration::from_secs(20))
        {
            return Ok(());
        }
        let id = self.identity.user(token).await?;
        if id != self.id {
            return Err(StatusCode::FORBIDDEN);
        }
        let mut cache = self
            .sessions
            .lock()
            .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
        cache.retain(|_, time| time.elapsed() < Duration::from_secs(20));
        if cache.len() < 64 {
            cache.insert(fingerprint, Instant::now());
        }
        Ok(())
    }
}
