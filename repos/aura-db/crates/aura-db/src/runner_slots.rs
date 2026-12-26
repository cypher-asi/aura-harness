//! Operator-approved runner capacity and write-once repository assignments.
//! The API cannot grant capacity. A lost allocation reply never frees a slot.

use crate::{queries, tenant::failed, DbError, Tenant, TenantTx};

/// One enabled grant for this tenant, GitHub user and approved release.
#[derive(Clone, Debug)]
pub struct RunnerSlot {
    automatic: bool,
    tenant: Tenant,
    github_id: i64,
    release: String,
    pub nonce: String,
    pub owner: String,
    pub target: String,
    pub snapshot: String,
    /// Permanent numeric ID and canonical lower-case name, if assigned.
    pub repository: Option<(i64, String)>,
}

/// Read only the currently approved pool. Disabled rows retain their bindings.
///
/// # Errors
/// Returns the database error if the catalog cannot be read.
pub async fn runner_slots(
    tx: &mut TenantTx,
    github_id: i64,
    release: &str,
) -> Result<Vec<RunnerSlot>, DbError> {
    let tenant = tx.tenant();
    let rows = sqlx::query_as::<_, (String, String, String, String, Option<i64>, Option<String>)>(
        queries::RUNNER_SLOTS,
    )
    .bind(tenant.org_id)
    .bind(tenant.user_id)
    .bind(github_id)
    .bind(release)
    .fetch_all(tx.conn())
    .await
    .map_err(|e| failed("read approved runner slots", &e))?;
    Ok(rows
        .into_iter()
        .map(|(nonce, owner, target, snapshot, id, name)| RunnerSlot {
            automatic: false,
            tenant,
            github_id,
            release: release.to_owned(),
            nonce,
            owner,
            target,
            snapshot,
            repository: id.zip(name),
        })
        .collect())
}

/// An assignment retains its key even when revoked or linked to another identity.
pub struct AutomaticRunner {
    pub slot: RunnerSlot,
    pub eligible: bool,
}

impl RunnerSlot {
    /// Candidate only. The caller must verify live repository authority before binding.
    #[must_use]
    pub fn automatic(
        tenant: Tenant,
        github_id: i64,
        nonce: String,
        owner: String,
        target: String,
        release: String,
        snapshot: String,
    ) -> Self {
        Self {
            automatic: true,
            tenant,
            github_id,
            nonce,
            owner,
            target,
            release,
            snapshot,
            repository: None,
        }
    }

    /// Immutable release or channel pin.
    #[must_use]
    pub fn pin(&self) -> &str {
        &self.release
    }

    /// # Errors
    /// Returns the database error if the account's assignments cannot be read.
    pub async fn assignments(
        tx: &mut TenantTx,
        github_id: i64,
    ) -> Result<Vec<AutomaticRunner>, DbError> {
        let tenant = tx.tenant();
        let rows =
            sqlx::query_as::<_, (String, String, String, String, String, i64, String, bool)>(
                queries::AUTOMATIC_RUNNERS,
            )
            .bind(tenant.org_id)
            .bind(tenant.user_id)
            .bind(github_id)
            .fetch_all(tx.conn())
            .await
            .map_err(|e| failed("read automatic runner assignments", &e))?;
        Ok(rows
            .into_iter()
            .map(
                |(nonce, owner, target, release, snapshot, id, name, eligible)| {
                    let mut slot =
                        Self::automatic(tenant, github_id, nonce, owner, target, release, snapshot);
                    slot.repository = Some((id, name));
                    AutomaticRunner { slot, eligible }
                },
            )
            .collect())
    }

    /// Reserve once after a live permission check. Only the insert winner may
    /// allocate. A competing request must repeat selection, never overwrite.
    ///
    /// # Errors
    /// Returns the database error if the reservation cannot be written.
    pub async fn bind(&self, tx: &mut TenantTx, id: i64, repo: &str) -> Result<bool, DbError> {
        if tx.tenant() != self.tenant
            || self.repository.is_some()
            || id <= 0
            || !repo
                .split_once('/')
                .is_some_and(|(owner, name)| owner == self.owner && !name.is_empty())
        {
            return Ok(false);
        }
        let result = sqlx::query(if self.automatic {
            queries::BIND_AUTOMATIC
        } else {
            queries::BIND_RUNNER
        })
        .bind(self.tenant.org_id)
        .bind(self.tenant.user_id)
        .bind(&self.nonce)
        .bind(self.github_id)
        .bind(&self.owner)
        .bind(&self.target)
        .bind(&self.release)
        .bind(&self.snapshot)
        .bind(id)
        .bind(repo)
        .execute(tx.conn())
        .await
        .map_err(|e| failed("bind runner slot", &e))?;
        Ok(result.rows_affected() == 1)
    }
}
