//! [`ensure_personal_org`]: the tenant of a zOS user, made at their first
//! sign-in (D5), so every row always has a real `org_id`.
//!
//! It is the one call that runs before a tenant exists: it looks the user
//! up by zOS id (`app.zos_user_id`, which `users_self` lets it read), and
//! otherwise creates the user, a personal org and the membership in one
//! transaction. Two first sign-ins at once meet on `users.zos_user_id`'s
//! unique key: the second finds the first's.

use crate::queries;
use crate::tenant::failed;
use crate::{DbError, PgPool, Tenant};
use sqlx::PgConnection;
use uuid::Uuid;

/// How many times a sign-in that met a concurrent one looks again.
const TRIES: usize = 3;

/// The tenant of zOS user `zos_user_id`: their personal org, created with
/// the user the first time.
///
/// # Errors
/// [`DbError::Query`] when the database refuses it.
pub async fn ensure_personal_org(pool: &PgPool, zos_user_id: &str) -> Result<Tenant, DbError> {
    for _ in 0..TRIES {
        let mut tx = pool.begin().await.map_err(|e| failed("begin", &e))?;
        sqlx::query(queries::SET_SIGNING_IN)
            .bind(zos_user_id)
            .execute(&mut *tx)
            .await
            .map_err(|e| failed("sign in", &e))?;
        if let Some(tenant) = existing(&mut tx, zos_user_id).await? {
            tx.commit().await.map_err(|e| failed("commit", &e))?;
            return Ok(tenant);
        }
        if let Some(tenant) = create(&mut tx, zos_user_id).await? {
            tx.commit().await.map_err(|e| failed("commit", &e))?;
            tracing::info!(org = %tenant.org_id, "created a personal org");
            return Ok(tenant);
        }
        // A concurrent first sign-in made the user: look again.
    }
    Err(DbError::Query {
        what: "make a personal org",
        target: "the database".to_string(),
        why: "concurrent sign-ins kept colliding".to_string(),
    })
}

/// The tenant of zOS user `zos_user_id` if they have signed in before:
/// their personal org, looked up without creating anything. For readers
/// that must write nothing, like `aura db verify`.
///
/// # Errors
/// [`DbError::Query`] when the database refuses it, or the user has no
/// org they own.
pub async fn find_personal_org(
    pool: &PgPool,
    zos_user_id: &str,
) -> Result<Option<Tenant>, DbError> {
    let mut tx = pool.begin().await.map_err(|e| failed("begin", &e))?;
    sqlx::query(queries::SET_SIGNING_IN)
        .bind(zos_user_id)
        .execute(&mut *tx)
        .await
        .map_err(|e| failed("sign in", &e))?;
    let found = existing(&mut tx, zos_user_id).await?;
    // It only read: roll back rather than commit.
    tx.rollback().await.map_err(|e| failed("roll back", &e))?;
    Ok(found)
}

/// The user's personal org, if they have one.
async fn existing(conn: &mut PgConnection, zos_user_id: &str) -> Result<Option<Tenant>, DbError> {
    let user: Option<Uuid> = sqlx::query_scalar(queries::USER_BY_ZOS)
        .bind(zos_user_id)
        .fetch_optional(&mut *conn)
        .await
        .map_err(|e| failed("find the user", &e))?;
    let Some(user_id) = user else {
        return Ok(None);
    };
    set_tenant(conn, Uuid::nil(), user_id).await?;
    let org: Option<Uuid> = sqlx::query_scalar(queries::PERSONAL_ORG_OF)
        .bind(user_id)
        .fetch_optional(&mut *conn)
        .await
        .map_err(|e| failed("find the personal org", &e))?;
    let Some(org_id) = org else {
        return Err(DbError::Query {
            what: "find the personal org",
            target: "the database".to_string(),
            why: "the user has no org they own".to_string(),
        });
    };
    Ok(Some(Tenant { org_id, user_id }))
}

/// A new user with a personal org; `None` when a concurrent sign-in made
/// the user first.
async fn create(conn: &mut PgConnection, zos_user_id: &str) -> Result<Option<Tenant>, DbError> {
    let tenant = Tenant {
        org_id: Uuid::now_v7(),
        user_id: Uuid::now_v7(),
    };
    set_tenant(conn, tenant.org_id, tenant.user_id).await?;
    let made: Option<Uuid> = sqlx::query_scalar(queries::INSERT_USER)
        .bind(tenant.user_id)
        .bind(zos_user_id)
        .fetch_optional(&mut *conn)
        .await
        .map_err(|e| failed("create the user", &e))?;
    if made.is_none() {
        return Ok(None);
    }
    sqlx::query(queries::INSERT_ORG)
        .bind(tenant.org_id)
        .bind("Personal")
        .bind(true)
        .execute(&mut *conn)
        .await
        .map_err(|e| failed("create the org", &e))?;
    sqlx::query(queries::INSERT_MEMBER)
        .bind(tenant.org_id)
        .bind(tenant.user_id)
        .bind("owner")
        .execute(&mut *conn)
        .await
        .map_err(|e| failed("add the owner", &e))?;
    Ok(Some(tenant))
}

async fn set_tenant(conn: &mut PgConnection, org_id: Uuid, user_id: Uuid) -> Result<(), DbError> {
    sqlx::query(queries::SET_TENANT)
        .bind(org_id.to_string())
        .bind(user_id.to_string())
        .execute(conn)
        .await
        .map_err(|e| failed("set the tenant", &e))?;
    Ok(())
}
