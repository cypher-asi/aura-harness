//! [`ShadowSync`]: copy each agent's record to Postgres.

use crate::domains::StampCache;
use crate::{kind, CheckedHeads, Domain, ShadowError, SyncStatus};
use aura_core_types::{AgentId, RecordEntry};
use aura_db::{
    acquire_writer, append, head, AgentKey, Lease, PgPool, RecordRow, Tenant, TenantTx, Uuid,
};
use aura_store_db::{RocksStore, SealCipher};
use aura_store_record::ReadStore;
use std::sync::Arc;
use std::time::Duration;

/// Most entries sent in one transaction.
pub(crate) const BATCH: usize = 500;

/// [`BATCH`] as `aura-db`'s scan takes it.
pub(crate) const BATCH_ROWS: u32 = 500;

const _: () = assert!(BATCH == BATCH_ROWS as usize);

/// How many record passes of [`ShadowSync::run`] go by between two
/// passes of its domains, the first being the first: every 30 seconds at
/// the app's 5-second passes. Domains change seldom, and each pass lists
/// all their rows.
pub const DOMAIN_EVERY: u32 = 6;

/// How long the writer lease lasts without a renewal; each pass renews it.
const LEASE: Duration = Duration::from_secs(60);

/// The lease in `AURA_DB_MODE=primary`: long enough that a short outage
/// doesn't hand the agent to another writer.
pub const PRIMARY_LEASE: Duration = Duration::from_secs(600);

/// What one agent's sync did.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AgentReport {
    pub agent: AgentId,
    /// Entries sent this time
    pub sent: u64,
    /// The local head, and Postgres's after the sync
    pub local_head: u64,
    pub remote_head: u64,
}

/// Copies one local store's records to Postgres for one tenant.
pub struct ShadowSync {
    pub(crate) local: Arc<RocksStore>,
    pub(crate) pool: PgPool,
    pub(crate) tenant: Tenant,
    pub(crate) cipher: Arc<SealCipher>,
    pub(crate) writer: Uuid,
    lease: Duration,
    /// The stores copied besides the record (phase 5)
    pub(crate) domains: Vec<Arc<dyn Domain>>,
    /// The stamped domains' last stamps and digests
    pub(crate) stamps: StampCache,
    /// Set in read mode: what each pass verified, for the reader
    pub(crate) checked: Option<CheckedHeads>,
    /// Set in primary mode: what each pass found, for the gate and the UI
    pub(crate) status: Option<SyncStatus>,
}

impl ShadowSync {
    /// A sync of `local` to `pool`'s database, as `tenant`.
    ///
    /// # Errors
    /// [`ShadowError::NotSealed`] when `local` has no cipher.
    pub fn new(local: Arc<RocksStore>, pool: PgPool, tenant: Tenant) -> Result<Self, ShadowError> {
        let cipher = local.cipher().cloned().ok_or(ShadowError::NotSealed)?;
        Ok(Self {
            local,
            pool,
            tenant,
            cipher,
            writer: Uuid::now_v7(),
            lease: LEASE,
            domains: Vec::new(),
            stamps: StampCache::default(),
            checked: None,
            status: None,
        })
    }

    /// This sync, taking leases as `writer`: a restarted app with the same
    /// id takes back its own leases at once instead of waiting for them to
    /// lapse.
    #[must_use]
    pub const fn with_writer(mut self, writer: Uuid) -> Self {
        self.writer = writer;
        self
    }

    /// This sync, copying `domains` too, every [`DOMAIN_EVERY`] passes of
    /// [`Self::run`], and comparing them in [`Self::verify_all`].
    #[must_use]
    pub fn with_domains(mut self, domains: Vec<Arc<dyn Domain>>) -> Self {
        self.domains = domains;
        self
    }

    /// This sync, taking leases for `lease` (60 seconds by default).
    #[must_use]
    pub const fn with_lease(mut self, lease: Duration) -> Self {
        self.lease = lease;
        self
    }

    /// This sync, keeping `checked` up to date for a reader
    /// (`AURA_DB_MODE=read`): an agent is verified the first time a pass
    /// sees it, and trusted up to what is synced after that, until a
    /// pass for it fails.
    #[must_use]
    pub fn with_checked(mut self, checked: CheckedHeads) -> Self {
        self.checked = Some(checked);
        self
    }

    /// Send `agent`'s entries that Postgres doesn't have, in order. Takes
    /// or renews this sync's writer lease on the agent first.
    ///
    /// # Errors
    /// [`ShadowError::Diverged`] or [`ShadowError::Ahead`] when the two
    /// disagree; [`ShadowError::Db`] (`NotWriter` when another writer
    /// holds the agent); [`ShadowError::Local`] when the local store
    /// can't be read.
    pub async fn sync_agent(&self, agent: AgentId) -> Result<AgentReport, ShadowError> {
        let local_head = self
            .blocking(move |store| store.get_head_seq(agent))
            .await?;
        let key = AgentKey(*agent.as_bytes());
        let mut tx = TenantTx::begin(&self.pool, self.tenant).await?;
        let lease = acquire_writer(&mut tx, key, self.writer, self.lease).await?;
        tx.commit().await?;
        let mut sent = 0;
        loop {
            let mut tx = TenantTx::begin(&self.pool, self.tenant).await?;
            let remote = head(&mut tx, key).await?;
            if remote.seq > local_head {
                return Err(ShadowError::Ahead {
                    agent,
                    local: local_head,
                    remote: remote.seq,
                });
            }
            if remote.seq == local_head {
                return Ok(AgentReport {
                    agent,
                    sent,
                    local_head,
                    remote_head: remote.seq,
                });
            }
            let rows = self
                .next_rows(agent, remote.seq, remote.hash.as_deref())
                .await?;
            sent += self.send(agent, &mut tx, lease, &rows).await?;
            tx.commit().await?;
        }
    }

    /// Sync every agent the local store has a record for. One agent's
    /// failure doesn't stop the others. With [`Self::with_checked`], each
    /// agent goes through [`Self::sync_trusting`].
    pub async fn sync_all(&self) -> Vec<Result<AgentReport, ShadowError>> {
        let agents = match self.blocking(|store| store.agents_with_records()).await {
            Ok(agents) => agents,
            Err(err) => return vec![Err(err)],
        };
        let mut reports = Vec::with_capacity(agents.len());
        for agent in agents {
            let report = match &self.checked {
                Some(checked) => self.sync_trusting(agent, checked).await,
                None => self.sync_agent(agent).await,
            };
            reports.push(report);
        }
        reports
    }

    /// Sync every agent every `every`, until `stop` turns true or its
    /// sender is gone. Failures are logged and retried on the next pass.
    /// With [`Self::primary`], each pass is a primary pass.
    pub async fn run(self, every: Duration, mut stop: tokio::sync::watch::Receiver<bool>) {
        let mut pass: u32 = 0;
        loop {
            if pass == 0 {
                self.log_domains(self.repair_domains().await);
            } else if pass.is_multiple_of(DOMAIN_EVERY) {
                self.log_domains(self.sync_domains().await);
            }
            pass = pass.wrapping_add(1);
            let reports = match &self.status {
                Some(status) => self.primary_pass(status).await,
                None => self.sync_all().await,
            };
            let offline = self.status.as_ref().and_then(SyncStatus::is_online) == Some(false);
            for report in reports {
                match report {
                    Ok(report) if report.sent > 0 => tracing::debug!(
                        agent = %report.agent,
                        sent = report.sent,
                        head = report.remote_head,
                        "shadow-synced the record"
                    ),
                    Ok(_) => {}
                    Err(err) if offline => {
                        tracing::debug!(error = %err, "Postgres is offline; buffering locally");
                    }
                    Err(err) => {
                        tracing::warn!(error = %err, "shadow sync failed; retrying next pass");
                    }
                }
            }
            tokio::select! {
                () = tokio::time::sleep(every) => {}
                changed = stop.changed() => {
                    if changed.is_err() || *stop.borrow() {
                        return;
                    }
                }
            }
        }
    }

    fn log_domains(&self, reports: Vec<Result<crate::DomainReport, ShadowError>>) {
        let offline = self.status.as_ref().and_then(SyncStatus::is_online) == Some(false);
        for report in reports {
            match report {
                Ok(report) if report.sent + report.deleted > 0 => tracing::debug!(
                    domain = report.domain,
                    sent = report.sent,
                    deleted = report.deleted,
                    "shadow-synced a store"
                ),
                Ok(_) => {}
                Err(err) if offline => tracing::debug!(error = %err, "Postgres is offline"),
                Err(err) => tracing::warn!(error = %err, "a store's shadow sync failed; retrying"),
            }
        }
    }

    /// The rows after `remote_seq`, up to [`BATCH`], chained from
    /// `remote_hash`; first checks the local entry at `remote_seq` is the
    /// one Postgres has.
    async fn next_rows(
        &self,
        agent: AgentId,
        remote_seq: u64,
        remote_hash: Option<&[u8]>,
    ) -> Result<Vec<RecordRow>, ShadowError> {
        let from = remote_seq.max(1);
        let entries = self
            .blocking(move |store| store.scan_record(agent, from, BATCH + 1))
            .await?;
        let mut prev = None;
        let mut rows = Vec::with_capacity(entries.len());
        for entry in entries {
            if entry.seq < remote_seq {
                continue;
            }
            if entry.seq == remote_seq {
                if Some(entry.tx.hash.as_bytes().as_slice()) != remote_hash {
                    return Err(ShadowError::Diverged {
                        agent,
                        seq: remote_seq,
                    });
                }
                prev = Some(entry.tx.hash.as_bytes().to_vec());
                continue;
            }
            let row = self.row(agent, &entry, prev.take())?;
            prev = Some(row.tx_hash.clone());
            rows.push(row);
            if rows.len() == BATCH {
                break;
            }
        }
        Ok(rows)
    }

    /// `entry` as a row: its body encoded and sealed.
    fn row(
        &self,
        agent: AgentId,
        entry: &RecordEntry,
        prev_hash: Option<Vec<u8>>,
    ) -> Result<RecordRow, ShadowError> {
        let encode = |why: String| ShadowError::Encode {
            agent,
            seq: entry.seq,
            why,
        };
        let plain = serde_json::to_vec(entry).map_err(|e| encode(e.to_string()))?;
        let body = self
            .cipher
            .seal(&plain)
            .map_err(|e| encode(e.to_string()))?;
        Ok(RecordRow {
            seq: entry.seq,
            tx_hash: entry.tx.hash.as_bytes().to_vec(),
            prev_hash,
            kind: kind::code(entry.tx.tx_type),
            body,
        })
    }

    async fn send(
        &self,
        agent: AgentId,
        tx: &mut TenantTx,
        lease: Lease,
        rows: &[RecordRow],
    ) -> Result<u64, ShadowError> {
        match append(tx, lease, rows).await {
            Ok(_) => Ok(u64::try_from(rows.len()).unwrap_or(u64::MAX)),
            Err(aura_db::DbError::SplitBrain { seq, .. }) => {
                Err(ShadowError::Diverged { agent, seq })
            }
            Err(err) => Err(err.into()),
        }
    }

    /// Run `read` on the local store off the async runtime.
    pub(crate) async fn blocking<T: Send + 'static>(
        &self,
        read: impl FnOnce(&RocksStore) -> Result<T, aura_store_record::StoreError> + Send + 'static,
    ) -> Result<T, ShadowError> {
        let store = Arc::clone(&self.local);
        tokio::task::spawn_blocking(move || read(&store))
            .await
            .map_err(|e| ShadowError::Task(e.to_string()))?
            .map_err(ShadowError::from)
    }
}
