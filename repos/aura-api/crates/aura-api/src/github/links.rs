//! [`GithubLinks`]: each Aura user's linked GitHub account.
//!
//! One row of aura-db's `keyed_rows` per user and org under table code
//! [`GITHUB_LINKS`] (listed in [`aura_db::ASSIGNED`]), key = the user's
//! id, body = the [`GithubLink`] as JSON, written by aura-api as one
//! writer, [`GITHUB_WRITER`]. Row-level security keeps every other
//! tenant's row out of reach.
//!
//! A link keeps who the user is on GitHub and, for display, what they
//! could reach when they linked. Never a token: every installation token
//! is checked against GitHub live when it is minted.

use async_trait::async_trait;
use aura_db::{DbError, KeyedRow, PgPool, Table, Tenant, TenantTx, Uuid};
use aura_hub_client::github::ConnectedRepo;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;
use std::sync::{Mutex, MutexGuard, PoisonError};

/// The table of GitHub links.
pub const GITHUB_LINKS: Table = Table::new(57, "github_links");

/// The `writer_id` of every link row: aura-api's GitHub links.
pub const GITHUB_WRITER: Uuid = Uuid::from_u128(0x6175_7261_2d61_7069_2d67_6974_6875_6201);

/// A user's linked GitHub account, as kept.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct GithubLink {
    /// GitHub's immutable user id: what every mint checks.
    pub github_user_id: u64,
    pub login: String,
    /// When it was linked or last re-linked, Unix milliseconds.
    pub linked_at_ms: i64,
    /// What the account reached through the App when linked.
    #[serde(default)]
    pub repos: Vec<ConnectedRepo>,
}

/// The link rows of a tenant.
#[async_trait]
pub trait GithubLinks: Send + Sync {
    /// The tenant's link, if any.
    async fn get(&self, tenant: Tenant) -> Result<Option<GithubLink>, DbError>;

    /// Keep `link` as the tenant's.
    async fn put(&self, tenant: Tenant, link: &GithubLink) -> Result<(), DbError>;

    /// Forget the tenant's link; none is fine.
    async fn delete(&self, tenant: Tenant) -> Result<(), DbError>;
}

/// [`GithubLinks`] in Postgres, through aura-db's keyed rows.
pub struct PgGithubLinks {
    pool: PgPool,
}

impl PgGithubLinks {
    /// Serve from `pool`.
    #[must_use]
    pub const fn new(pool: PgPool) -> Self {
        Self { pool }
    }
}

#[async_trait]
impl GithubLinks for PgGithubLinks {
    async fn get(&self, tenant: Tenant) -> Result<Option<GithubLink>, DbError> {
        let mut tx = TenantTx::begin(&self.pool, tenant).await?;
        let rows = aura_db::keyed_rows(&mut tx, GITHUB_WRITER, GITHUB_LINKS).await?;
        Ok(rows
            .into_iter()
            .find(|row| row.key == tenant.user_id.as_bytes())
            .and_then(|row| parsed(&row.body)))
    }

    async fn put(&self, tenant: Tenant, link: &GithubLink) -> Result<(), DbError> {
        let body = serde_json::to_vec(link).map_err(|e| DbError::Query {
            what: "encode a GitHub link row",
            target: GITHUB_LINKS.name().to_string(),
            why: e.to_string(),
        })?;
        let row = KeyedRow {
            key: tenant.user_id.as_bytes().to_vec(),
            digest: Sha256::digest(&body).to_vec(),
            body,
        };
        let mut tx = TenantTx::begin(&self.pool, tenant).await?;
        aura_db::put_keyed(&mut tx, GITHUB_WRITER, GITHUB_LINKS, &[row]).await?;
        tx.commit().await
    }

    async fn delete(&self, tenant: Tenant) -> Result<(), DbError> {
        let mut tx = TenantTx::begin(&self.pool, tenant).await?;
        let keys = [tenant.user_id.as_bytes().to_vec()];
        aura_db::delete_keyed(&mut tx, GITHUB_WRITER, GITHUB_LINKS, &keys).await?;
        tx.commit().await
    }
}

/// A kept body as a link; one that isn't is left out and logged.
fn parsed(body: &[u8]) -> Option<GithubLink> {
    serde_json::from_slice(body)
        .map_err(|error| tracing::warn!(%error, "a kept GitHub link doesn't read; left out"))
        .ok()
}

/// [`GithubLinks`] in memory, for tests that run without Postgres.
#[doc(hidden)]
#[derive(Default)]
pub struct MemoryGithubLinks {
    rows: Mutex<BTreeMap<(Uuid, Uuid), GithubLink>>,
}

impl MemoryGithubLinks {
    fn locked(&self) -> MutexGuard<'_, BTreeMap<(Uuid, Uuid), GithubLink>> {
        // Every write is one insert or remove: a panic leaves whole rows.
        self.rows.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

#[async_trait]
impl GithubLinks for MemoryGithubLinks {
    async fn get(&self, tenant: Tenant) -> Result<Option<GithubLink>, DbError> {
        Ok(self.locked().get(&(tenant.org_id, tenant.user_id)).cloned())
    }

    async fn put(&self, tenant: Tenant, link: &GithubLink) -> Result<(), DbError> {
        self.locked()
            .insert((tenant.org_id, tenant.user_id), link.clone());
        Ok(())
    }

    async fn delete(&self, tenant: Tenant) -> Result<(), DbError> {
        self.locked().remove(&(tenant.org_id, tenant.user_id));
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_link_round_trips_and_the_table_code_is_assigned() {
        let link = GithubLink {
            github_user_id: 7,
            login: "octo".into(),
            linked_at_ms: 1,
            repos: vec![ConnectedRepo {
                full_name: "o/r".into(),
                id: 2,
                installation_id: 3,
                permission: "write".into(),
            }],
        };
        let json = serde_json::to_vec(&link).unwrap();
        assert_eq!(parsed(&json), Some(link));
        assert!(aura_db::ASSIGNED.contains(&(GITHUB_LINKS.code(), GITHUB_LINKS.name())));
        assert_ne!(GITHUB_WRITER, crate::hubs::HUB_WRITER);
    }

    #[tokio::test]
    async fn memory_links_are_per_tenant() {
        let links = MemoryGithubLinks::default();
        let one = Tenant {
            org_id: Uuid::from_u128(1),
            user_id: Uuid::from_u128(2),
        };
        let other = Tenant {
            org_id: Uuid::from_u128(1),
            user_id: Uuid::from_u128(3),
        };
        let link = GithubLink {
            github_user_id: 7,
            login: "octo".into(),
            linked_at_ms: 1,
            repos: Vec::new(),
        };
        links.put(one, &link).await.unwrap();
        assert_eq!(links.get(one).await.unwrap(), Some(link));
        assert_eq!(links.get(other).await.unwrap(), None);
        links.delete(one).await.unwrap();
        assert_eq!(links.get(one).await.unwrap(), None);
    }
}
