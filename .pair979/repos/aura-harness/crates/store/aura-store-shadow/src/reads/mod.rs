//! [`PgReads`]: the local store, with record scans served from Postgres
//! for entries [`CheckedHeads`] trusts (`AURA_DB_MODE=read`,
//! `docs/postgres-migration.md` section 8, phase 3).
//!
//! # Invariants
//!
//! * Every read returns what the local store would: Postgres serves only
//!   seqs at or below the agent's checked head, each row opened, decoded
//!   and matched to its seq and hash, and the rest comes from the local
//!   store.
//! * Any failure reads locally instead: no reader, a paused reader, a
//!   timeout, a database error or a row that isn't right. A bad row also
//!   drops the agent's trust; a timeout or database error pauses
//!   Postgres reads for [`PAUSE`], so a database that is down costs one
//!   wait, not one per read.
//! * Nothing is written to Postgres, and every write goes to the local
//!   store, as do every read but `scan_record`.

mod reader;
mod rows;
mod store;
#[cfg(test)]
mod tests;

use crate::{CheckedHeads, ShadowError};
use aura_core_types::{AgentId, RecordEntry};
use aura_db::{AgentKey, DbError, PgPool, Tenant};
use aura_store_db::{RocksStore, SealCipher};
use reader::{Failure, Reader};
use std::future::Future;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{mpsc, Arc, Mutex, OnceLock, PoisonError};
use std::time::{Duration, Instant};

/// How long Postgres reads stop after a timeout or a database error.
pub const PAUSE: Duration = Duration::from_secs(30);

/// The local store, with record scans from Postgres where it is trusted.
pub struct PgReads {
    local: Arc<RocksStore>,
    cipher: Arc<SealCipher>,
    checked: CheckedHeads,
    reader: OnceLock<Reader>,
    paused_until: Mutex<Option<Instant>>,
    served: AtomicU64,
    notes: Notes,
}

/// Which notes have been logged at their first level already.
#[derive(Default)]
struct Notes {
    served: AtomicBool,
    timeout: AtomicBool,
    db: AtomicBool,
    bad_row: AtomicBool,
}

impl Notes {
    /// Whether `flag` is being set for the first time.
    fn first(flag: &AtomicBool) -> bool {
        !flag.swap(true, Ordering::Relaxed)
    }
}

impl PgReads {
    /// Reads of `local`, from Postgres where `checked` trusts the copy,
    /// once [`Self::connect`] has connected.
    ///
    /// # Errors
    /// [`ShadowError::NotSealed`] when `local` has no cipher: the copy's
    /// bodies are sealed with it.
    pub fn new(local: Arc<RocksStore>, checked: CheckedHeads) -> Result<Self, ShadowError> {
        let cipher = local.cipher().cloned().ok_or(ShadowError::NotSealed)?;
        Ok(Self {
            local,
            cipher,
            checked,
            reader: OnceLock::new(),
            paused_until: Mutex::new(None),
            served: AtomicU64::new(0),
            notes: Notes::default(),
        })
    }

    /// Start reading from Postgres as `tenant`, on a thread of its own
    /// whose pool `connect` makes there. Returns at once, with where the
    /// connection's outcome is told; until it connects, reads are local.
    ///
    /// # Errors
    /// [`ShadowError::Task`] when it was started already or its thread
    /// can't be.
    pub fn connect<F, Fut>(
        &self,
        tenant: Tenant,
        connect: F,
    ) -> Result<mpsc::Receiver<Result<(), String>>, ShadowError>
    where
        F: FnOnce() -> Fut + Send + 'static,
        Fut: Future<Output = Result<PgPool, DbError>>,
    {
        if self.reader.get().is_some() {
            return Err(ShadowError::Task(
                "Postgres reads started already".to_string(),
            ));
        }
        let (told, outcome) = mpsc::sync_channel(1);
        let reader = Reader::start(tenant, connect, told)
            .map_err(|e| ShadowError::Task(format!("starting the reader thread: {e}")))?;
        self.reader
            .set(reader)
            .map_err(|_| ShadowError::Task("Postgres reads started already".to_string()))?;
        Ok(outcome)
    }

    /// How many scans Postgres has served.
    #[must_use]
    pub fn served_from_postgres(&self) -> u64 {
        self.served.load(Ordering::Relaxed)
    }

    /// The trust this reader reads by.
    #[must_use]
    pub const fn checked(&self) -> &CheckedHeads {
        &self.checked
    }

    /// The scan of `limit` entries of `agent` from `from`: the part
    /// Postgres may serve from it, then the rest from the local store.
    fn scan(
        &self,
        agent: AgentId,
        from: u64,
        limit: usize,
    ) -> Result<Vec<RecordEntry>, aura_store_record::StoreError> {
        use aura_store_record::ReadStore as _;
        let from = from.max(1);
        let Some(mut entries) = self.served_by_postgres(agent, from, limit) else {
            return self.local.scan_record(agent, from, limit);
        };
        let rest = limit - entries.len();
        if rest > 0 {
            let next = from + u64::try_from(entries.len()).unwrap_or(u64::MAX);
            entries.extend(self.local.scan_record(agent, next, rest)?);
        }
        Ok(entries)
    }

    /// The entries Postgres may serve of a scan from `from`, when it can.
    fn served_by_postgres(
        &self,
        agent: AgentId,
        from: u64,
        limit: usize,
    ) -> Option<Vec<RecordEntry>> {
        let checked = self.checked.get(agent)?;
        let want = rows::rows_wanted(from, checked, limit);
        if want == 0 || self.is_paused() {
            return None;
        }
        let reader = self.reader.get().filter(|reader| reader.is_connected())?;
        match reader.scan(AgentKey(*agent.as_bytes()), from, want) {
            Ok(found) => self.opened(agent, from, want, &found),
            Err(failure) => {
                self.failed(&failure);
                None
            }
        }
    }

    /// `found` opened, or `None` with the agent's trust dropped.
    fn opened(
        &self,
        agent: AgentId,
        from: u64,
        want: u32,
        found: &[aura_db::RecordRow],
    ) -> Option<Vec<RecordEntry>> {
        match rows::open_all(&self.cipher, from, want, found) {
            Ok(entries) => {
                self.served.fetch_add(1, Ordering::Relaxed);
                if Notes::first(&self.notes.served) {
                    tracing::info!(%agent, "record reads are coming from Postgres");
                }
                Some(entries)
            }
            Err(why) => {
                self.checked.forget(agent);
                if Notes::first(&self.notes.bad_row) {
                    tracing::warn!(%agent, %why, "a record read from Postgres was wrong; reading locally");
                } else {
                    tracing::debug!(%agent, %why, "a record read from Postgres was wrong");
                }
                None
            }
        }
    }

    /// Pause Postgres reads after `failure`, and say so.
    fn failed(&self, failure: &Failure) {
        let pause = Instant::now() + PAUSE;
        *self
            .paused_until
            .lock()
            .unwrap_or_else(PoisonError::into_inner) = Some(pause);
        let (flag, why) = match failure {
            Failure::Timeout => (&self.notes.timeout, "no answer in time".to_string()),
            Failure::Db(err) => (&self.notes.db, err.to_string()),
        };
        if Notes::first(flag) {
            tracing::warn!(%why, pause_secs = PAUSE.as_secs(), "Postgres reads failed; reading locally");
        } else {
            tracing::debug!(%why, "Postgres reads failed");
        }
    }

    fn is_paused(&self) -> bool {
        let mut until = self
            .paused_until
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        match *until {
            Some(at) if Instant::now() < at => true,
            Some(_) => {
                *until = None;
                false
            }
            None => false,
        }
    }
}
