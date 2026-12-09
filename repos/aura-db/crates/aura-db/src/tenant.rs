//! Tenants: who a query runs for, and the transaction that holds it.
//!
//! Every query on org data runs in a [`TenantTx`], so there is no unscoped
//! API: the transaction sets `app.org_id` and `app.user_id` for itself only
//! (`set_config(.., true)`), which row-level security reads as its
//! backstop, and the query functions filter by the same `org_id`.

use crate::error::describe;
use crate::{queries, DbError, PgPool};
use sqlx::{Postgres, Transaction};
use uuid::Uuid;

/// Who a query runs for: the org whose rows it may touch, and the user
/// acting in it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Tenant {
    pub org_id: Uuid,
    pub user_id: Uuid,
}

/// A transaction scoped to one [`Tenant`]. Dropped without
/// [`Self::commit`], it rolls back.
pub struct TenantTx {
    tx: Transaction<'static, Postgres>,
    tenant: Tenant,
}

impl TenantTx {
    /// Open a transaction on `pool` for `tenant`.
    ///
    /// # Errors
    /// [`DbError::Query`] when no connection is free or the tenant can't be
    /// set.
    pub async fn begin(pool: &PgPool, tenant: Tenant) -> Result<Self, DbError> {
        let mut tx = pool.begin().await.map_err(|e| failed("begin", &e))?;
        sqlx::query(queries::SET_TENANT)
            .bind(tenant.org_id.to_string())
            .bind(tenant.user_id.to_string())
            .execute(&mut *tx)
            .await
            .map_err(|e| failed("set the tenant", &e))?;
        Ok(Self { tx, tenant })
    }

    /// Who it runs for.
    #[must_use]
    pub const fn tenant(&self) -> Tenant {
        self.tenant
    }

    /// Make its writes last.
    ///
    /// # Errors
    /// [`DbError::Query`] when the commit fails; nothing was written.
    pub async fn commit(self) -> Result<(), DbError> {
        self.tx.commit().await.map_err(|e| failed("commit", &e))
    }

    /// The transaction's connection, still scoped to its tenant by RLS:
    /// for tests that check what a query with no `org_id` filter sees.
    #[doc(hidden)]
    pub fn raw(&mut self) -> &mut sqlx::PgConnection {
        &mut self.tx
    }

    /// The connection, for the query functions of this crate.
    pub(crate) fn conn(&mut self) -> &mut sqlx::PgConnection {
        &mut self.tx
    }
}

/// An org, as its own transactions see it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Org {
    pub org_id: Uuid,
    pub name: String,
    pub personal: bool,
}

/// A member of an org.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Member {
    pub user_id: Uuid,
    pub role: String,
}

/// `tx`'s org.
///
/// # Errors
/// [`DbError::Query`] when it isn't found or the query fails.
pub async fn org(tx: &mut TenantTx) -> Result<Org, DbError> {
    let org_id = tx.tenant.org_id;
    let (org_id, name, personal): (Uuid, String, bool) = sqlx::query_as(queries::ORG)
        .bind(org_id)
        .fetch_one(tx.conn())
        .await
        .map_err(|e| failed("read the org", &e))?;
    Ok(Org {
        org_id,
        name,
        personal,
    })
}

/// `tx`'s org's members.
///
/// # Errors
/// [`DbError::Query`] when the query fails.
pub async fn members(tx: &mut TenantTx) -> Result<Vec<Member>, DbError> {
    let org_id = tx.tenant.org_id;
    let rows: Vec<(Uuid, String)> = sqlx::query_as(queries::MEMBERS)
        .bind(org_id)
        .fetch_all(tx.conn())
        .await
        .map_err(|e| failed("read the members", &e))?;
    Ok(rows
        .into_iter()
        .map(|(user_id, role)| Member { user_id, role })
        .collect())
}

/// The error for `what` failing with `err`. A failure to reach the
/// database at all (no connection opened in time, the network, TLS) is
/// [`DbError::Connect`], not a failed statement: with a lazy pool it is
/// the first query that finds the database down.
pub(crate) fn failed(what: &'static str, err: &sqlx::Error) -> DbError {
    let target = "the database".to_string();
    let why = describe(err);
    match err {
        sqlx::Error::PoolTimedOut | sqlx::Error::Io(_) | sqlx::Error::Tls(_) => {
            DbError::Connect { target, why }
        }
        _ => DbError::Query { what, target, why },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_database_out_of_reach_is_a_connect_error_not_a_failed_query() {
        for err in [
            sqlx::Error::PoolTimedOut,
            sqlx::Error::Io(std::io::Error::from(std::io::ErrorKind::ConnectionRefused)),
        ] {
            assert!(
                matches!(failed("sign in", &err), DbError::Connect { .. }),
                "{err}"
            );
        }
        assert!(matches!(
            failed("sign in", &sqlx::Error::RowNotFound),
            DbError::Query {
                what: "sign in",
                ..
            }
        ));
    }
}
